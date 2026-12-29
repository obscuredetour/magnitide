//! Kobalt's reading sessions (`kobalt.sqlite` in its profile; on a Kobo,
//! `.adds/kobalt/userdata/`), as sessions.
//!
//! Kobalt records sessions itself (`reading_sessions`): a UUID, the book,
//! when it started and was last seen, and the time actually spent reading,
//! which leaves out its menus and sleep. So there is nothing to put
//! together here, and a session seen again is known by its UUID.
//!
//! What it doesn't give is a fingerprint the library knows: its own is a
//! hash of the book's contents, not KOReader's of the file. It does say
//! where the file is on the device, so while the device is connected the
//! file is fingerprinted there, KOReader's way ([`crate::fingerprint`]),
//! and the book is known the same whichever reader opened it. A file that's
//! gone leaves the title and author to go by.
//!
//! Kobalt closes its database to one plain file before the device is shared
//! over USB, and nothing else may write to it: like KOReader's, it's copied
//! and the copy read.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::position::BookText;
use super::{Document, NewSession, Snapshot, columns, on_device};
use crate::error::{Error, Result};
use crate::fingerprint::partial_md5;

/// Kobalt's SQLite application id: "KAN1".
const APPLICATION_ID: u32 = 0x4B41_4E31;

/// Kobalt's database on a device mounted at `root`, if it's there.
pub fn database_on(root: &Path) -> Option<PathBuf> {
    // Beta 10 and earlier kept the profile one folder up.
    [".adds/kobalt/userdata/kobalt.sqlite", ".adds/kobalt/kobalt.sqlite"]
        .iter()
        .map(|p| root.join(p))
        .find(|p| p.is_file())
}

/// Whether the file at `path` is a Kobalt database, from its header alone
/// (the application id, bytes 68–71).
pub fn is_database(path: &Path) -> bool {
    let mut id = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut f| f.seek(SeekFrom::Start(68)).and_then(|_| f.read_exact(&mut id)))
        .is_ok_and(|()| u32::from_be_bytes(id) == APPLICATION_ID)
}

/// Every book with reading in the Kobalt database at `path`, and its
/// sessions. `device` is where the device it came from is mounted, when
/// it's connected: the books' files are found (and fingerprinted) there.
pub fn read(path: &Path, device: Option<&Path>) -> Result<Vec<(Document, Vec<NewSession>)>> {
    let copy = Snapshot::of(path)?;
    let conn = Connection::open(&copy.file)?;
    let result = read_from(&conn, device);
    drop(conn);
    result
}

fn unrecognised(why: &str) -> Error {
    Error::Import(format!("This isn't a Kobalt database Magnitide can read ({why})."))
}

fn read_from(conn: &Connection, device: Option<&Path>) -> Result<Vec<(Document, Vec<NewSession>)>> {
    let id: i64 =
        conn.query_row("PRAGMA application_id", [], |r| r.get(0)).map_err(|_| unrecognised("not a database"))?;
    if id != i64::from(APPLICATION_ID) {
        return Err(unrecognised("it isn't Kobalt's"));
    }
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let have = columns(conn, "reading_sessions")?;
    let needed = ["id", "book", "source_key", "title", "author", "started", "observed", "active_ms"];
    if let Some(missing) = needed.iter().find(|c| !have.contains(**c)) {
        return Err(unrecognised(&if have.is_empty() {
            format!("format {version} keeps no reading sessions")
        } else {
            format!("format {version} has no reading_sessions.{missing}")
        }));
    }

    struct Book {
        document: Document,
        sessions: Vec<NewSession>,
        /// The book's text, measured, when its file is at hand: what turns
        /// the places Kobalt notes into how far through the book they are.
        text: Option<BookText>,
    }
    // Where a sitting started and ended, where this Kobalt notes it.
    let places = if have.contains("start_position") && have.contains("end_position") {
        "start_position, end_position"
    } else {
        "NULL, NULL"
    };
    let mut books: BTreeMap<String, Book> = BTreeMap::new();
    // How far through each book it is, where this Kobalt keeps that.
    let state = columns(conn, "book_state")?;
    let percent = if have.contains("identity") && state.contains("identity") && state.contains("payload") {
        "(SELECT json_extract(b.payload, '$.percent') FROM book_state b
          WHERE b.identity = s.identity AND json_valid(b.payload))"
    } else {
        "NULL"
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT id, book, source_key, title, author, started, observed, active_ms, {percent}, {places}
         FROM reading_sessions s ORDER BY started",
    ))?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, i64>(6)?,
            r.get::<_, i64>(7)?,
            r.get::<_, Option<f64>>(8).unwrap_or(None),
            r.get::<_, Option<String>>(9).unwrap_or(None),
            r.get::<_, Option<String>>(10).unwrap_or(None),
        ))
    })?;
    for row in rows {
        let (id, book, source_key, title, author, started_ms, observed_ms, active_ms, percent, from, to) = row?;
        let entry = books.entry(book).or_insert_with(|| {
            let file = device.and_then(|root| on_device(root, &source_key));
            Book {
                document: Document {
                    fingerprint: file.as_deref().and_then(|f| partial_md5(f).ok()),
                    title: String::new(),
                    authors: Vec::new(),
                    percent: percent.filter(|p| (0.0..=100.0).contains(p)).map(|p| p.round() as u8),
                    left_secs: None,
                    // Kobalt reads inside Kobo's software, which keeps these.
                    status: None,
                    finished: None,
                },
                sessions: Vec::new(),
                text: file.as_deref().and_then(BookText::open),
            }
        });
        // As the book was named when it was last read.
        entry.document.title = title.trim().to_owned();
        entry.document.authors = Some(author.trim().to_owned()).filter(|a| !a.is_empty()).into_iter().collect();
        let active_secs = (active_ms + 500) / 1000;
        // Opened and put down again.
        if active_secs == 0 {
            continue;
        }
        let started = started_ms / 1000;
        // Kobalt notes places in the book's file, not how far through it
        // they are: that's worked out from the file, while it's at hand.
        let mut through =
            |place: Option<String>| entry.text.as_mut().zip(place).and_then(|(text, p)| text.progress(&p));
        entry.sessions.push(NewSession {
            id: Some(id),
            started,
            ended: (observed_ms / 1000).max(started),
            active_secs,
            // Kobalt counts no pages.
            pages: 0,
            start_progress: through(from),
            end_progress: through(to),
        });
    }
    Ok(books.into_values().map(|b| (b.document, b.sessions)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::readlog::{LOCAL_READER, ReadingLog, Source};

    /// Kobalt's `reading_sessions` (profile schema 4), as on a Kobo running 1.0 beta.
    const SCHEMA: &str = "
        PRAGMA application_id = 1262571057;
        CREATE TABLE reading_sessions(id TEXT PRIMARY KEY NOT NULL,book TEXT NOT NULL,
            identity TEXT NOT NULL,fingerprint TEXT NOT NULL,source_key TEXT NOT NULL,title TEXT NOT NULL,
            author TEXT NOT NULL,started INTEGER NOT NULL CHECK(started>=0),
            observed INTEGER NOT NULL CHECK(observed>=started),
            active_ms INTEGER NOT NULL CHECK(active_ms>=0),start_position TEXT NOT NULL,end_position TEXT NOT NULL,
            status TEXT NOT NULL CHECK(status IN ('active','completed','interrupted')));
        PRAGMA user_version = 4;";

    /// (id, book file on the device, title, author, started, observed, active), times in milliseconds.
    type Row<'a> = (&'a str, &'a str, &'a str, &'a str, i64, i64, i64);

    fn database(path: &Path, rows: &[Row]) {
        let _ = std::fs::remove_file(path);
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        for (id, file, title, author, started, observed, active) in rows {
            let key = format!("file:///mnt/onboard/{file}");
            conn.execute(
                "INSERT INTO reading_sessions VALUES (?1, ?2, ?3, 'kobalts-own-hash', ?3, ?4, ?5, ?6, ?7, ?8,
                   '/body[1]', '/body[1]', 'completed')",
                (id, format!("file-{file}"), &key, title, author, started, observed, active),
            )
            .unwrap();
        }
    }

    #[test]
    fn sessions_come_as_kobalt_kept_them_and_books_are_fingerprinted_on_the_device() {
        let tmp = tempfile::tempdir().unwrap();
        let device = tmp.path().join("KOBOeReader");
        let profile = device.join(".adds/kobalt/userdata");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::create_dir_all(device.join("Bennett, Robert Jackson")).unwrap();
        let book = device.join("Bennett, Robert Jackson/The Tainted Cup.kepub.epub");
        std::fs::write(&book, "the book's bytes").unwrap();
        let db = profile.join("kobalt.sqlite");
        database(
            &db,
            &[
                (
                    "{a}",
                    "Bennett, Robert Jackson/The Tainted Cup.kepub.epub",
                    "The Tainted Cup",
                    "Robert Jackson Bennett",
                    1_000_000,
                    2_420_000,
                    282_403,
                ),
                // Opened and closed: nothing read.
                (
                    "{b}",
                    "Bennett, Robert Jackson/The Tainted Cup.kepub.epub",
                    "The Tainted Cup",
                    "Robert Jackson Bennett",
                    3_000_000,
                    3_001_000,
                    120,
                ),
                ("{c}", "gone.epub", "Gone From the Device", "", 5_000_000, 5_600_000, 600_000),
                ("{d}", "../../etc/passwd", "Outside", "", 6_000_000, 6_600_000, 600_000),
            ],
        );
        assert_eq!(database_on(&device), Some(db.clone()));
        assert!(is_database(&db));
        assert!(!is_database(&book));

        let before = std::fs::read(&db).unwrap();
        let books = read(&db, Some(&device)).unwrap();
        assert_eq!(std::fs::read(&db).unwrap(), before, "the database itself is untouched");
        assert_eq!(std::fs::read_dir(&profile).unwrap().count(), 1);

        let cup = books.iter().find(|(d, _)| d.title == "The Tainted Cup").unwrap();
        assert_eq!(cup.0.fingerprint, Some(partial_md5(&book).unwrap()));
        assert_eq!(cup.0.authors, ["Robert Jackson Bennett"]);
        assert_eq!(
            cup.1,
            [NewSession {
                id: Some("{a}".into()),
                started: 1_000,
                ended: 2_420,
                active_secs: 282,
                pages: 0,
                start_progress: None,
                end_progress: None
            }]
        );
        for title in ["Gone From the Device", "Outside"] {
            let (document, sessions) = books.iter().find(|(d, _)| d.title == title).unwrap();
            assert_eq!((document.fingerprint.as_deref(), document.authors.len(), sessions.len()), (None, 0, 1));
        }
        // Away from the device, there's only the title to go by.
        assert!(read(&db, None).unwrap().iter().all(|(d, _)| d.fingerprint.is_none()));
    }

    #[test]
    fn the_places_a_sitting_started_and_ended_say_how_far_it_got_while_the_book_is_at_hand() {
        let tmp = tempfile::tempdir().unwrap();
        let device = tmp.path().join("KOBOeReader");
        std::fs::create_dir_all(&device).unwrap();
        // Three chapters of 100, 300 and 100 letters.
        crate::readlog::position::tests::make_book(&device.join("book.kepub.epub"));
        std::fs::write(device.join("notes.epub"), "no book at all").unwrap();
        let db = tmp.path().join("kobalt.sqlite");
        database(
            &db,
            &[
                ("{a}", "book.kepub.epub", "A Book", "", 1_000_000, 1_600_000, 300_000),
                ("{b}", "book.kepub.epub", "A Book", "", 2_000_000, 2_600_000, 300_000),
                ("{c}", "notes.epub", "Notes", "", 3_000_000, 3_600_000, 300_000),
            ],
        );
        let conn = Connection::open(&db).unwrap();
        let place = |id: &str, from: &str, to: &str| {
            conn.execute(
                "UPDATE reading_sessions SET start_position = ?2, end_position = ?3 WHERE id = ?1",
                (id, from, to),
            )
            .unwrap();
        };
        place("{a}", "/body[1]/DocFragment[1]/body[1]/p[1]/text()[1].0", "/body[1]/DocFragment[2]/body[1]/div[1]/p[2]");
        // A place Kobalt couldn't name leaves that end unknown.
        place("{b}", "/body[1]/DocFragment[2]/body[1]/div[1]/p[2]", "");
        place("{c}", "/body[1]/DocFragment[1]/body[1]", "/body[1]/DocFragment[1]/body[1]");
        drop(conn);

        let got = |device: Option<&Path>| -> Vec<(Option<f64>, Option<f64>)> {
            let books = read(&db, device).unwrap();
            books.iter().flat_map(|(_, s)| s.iter().map(|s| (s.start_progress, s.end_progress))).collect()
        };
        assert_eq!(got(Some(&device)), [(Some(0.0), Some(0.4)), (Some(0.4), None), (None, None)]);
        // Away from the device there's no book to measure; what the log already knows stays (see `import`).
        assert_eq!(got(None), [(None, None); 3]);
    }

    #[test]
    fn a_session_seen_again_is_the_same_one_even_once_its_book_is_named_differently() {
        let tmp = tempfile::tempdir().unwrap();
        let device = tmp.path().join("KOBOeReader");
        std::fs::create_dir_all(&device).unwrap();
        std::fs::write(device.join("dune.epub"), "dune").unwrap();
        let db = tmp.path().join("kobalt.sqlite");
        let mut log = ReadingLog::in_memory().unwrap();

        database(&db, &[("{a}", "dune.epub", "Dune", "Frank Herbert", 1_000_000, 1_600_000, 300_000)]);
        let report =
            log.import(LOCAL_READER, Source::Kobalt, Some("Kobo"), &read(&db, Some(&device)).unwrap()).unwrap();
        assert_eq!((report.sessions, report.added), (1, 1));

        // The sitting went on, there's another, and the file has left the device.
        std::fs::remove_file(device.join("dune.epub")).unwrap();
        database(
            &db,
            &[
                ("{a}", "dune.epub", "Dune", "Frank Herbert", 1_000_000, 2_200_000, 900_000),
                ("{b}", "dune.epub", "Dune", "Frank Herbert", 9_000_000, 9_300_000, 240_000),
            ],
        );
        let report =
            log.import(LOCAL_READER, Source::Kobalt, Some("Kobo"), &read(&db, Some(&device)).unwrap()).unwrap();
        assert_eq!((report.sessions, report.added), (2, 1));
        assert_eq!(
            log.import(LOCAL_READER, Source::Kobalt, Some("Kobo"), &read(&db, Some(&device)).unwrap()).unwrap().added,
            0
        );

        let sessions = log.sessions(LOCAL_READER).unwrap();
        let spans: Vec<(i64, i64, i64)> = sessions.iter().map(|s| (s.started, s.ended, s.active_secs)).collect();
        assert_eq!(spans, [(1_000, 2_200, 900), (9_000, 9_300, 240)]);
        // The first stays under the fingerprinted book it was filed with.
        let documents = log.documents(LOCAL_READER).unwrap();
        let fingerprinted = documents.iter().find(|d| d.document.fingerprint.is_some()).unwrap();
        assert_eq!(sessions[0].document, fingerprinted.id);
        assert!(sessions.iter().all(|s| s.source == Source::Kobalt));
    }

    #[test]
    fn other_databases_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let other = tmp.path().join("other.sqlite");
        Connection::open(&other).unwrap().execute_batch("CREATE TABLE reading_sessions (id TEXT);").unwrap();
        assert!(!is_database(&other));
        assert!(read(&other, None).unwrap_err().to_string().contains("isn't Kobalt's"));

        // Kobalt's, from before it kept sessions.
        let old = tmp.path().join("old.sqlite");
        Connection::open(&old)
            .unwrap()
            .execute_batch(
                "PRAGMA application_id = 1262571057; CREATE TABLE books (book TEXT); PRAGMA user_version = 2;",
            )
            .unwrap();
        assert!(is_database(&old));
        assert!(read(&old, None).unwrap_err().to_string().contains("format 2 keeps no reading sessions"));
    }
}
