//! What Kobo's own software recorded (`.kobo/KoboReader.sqlite`), as
//! sessions.
//!
//! Kobo keeps, for every book, when it was opened and when it was closed
//! again: two rows of its `Event` table (types 1020 and 1021), each with a
//! list of times packed the way Qt writes a map of values. A session is an
//! opening and the closing that follows it, and its time is all of that:
//! Kobo doesn't tell reading from a page left open, and the time it shows
//! as a book's own (`TimeSpentReading`) is the sum of the same spans. It
//! counts no pages.
//!
//! A book it names by where the file is on the device (a sideloaded one) is
//! fingerprinted there, KOReader's way ([`crate::fingerprint`]), so it's
//! the same book whichever reader opened it. One from Kobo's store has only
//! its title and author to go by.
//!
//! The database is the device's own and Kobo's software rewrites it freely:
//! it's copied and the copy read, like the others.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::{Document, EARLIEST, Mark, NewSession, ReadStatus, Snapshot, columns, on_device};
use crate::error::{Error, Result};
use crate::fingerprint::partial_md5;

/// `Event.EventType` of the row listing when a book was opened, and closed.
const OPENED: i64 = 1020;
const CLOSED: i64 = 1021;

/// `content.ContentType` of a book (the rest are its chapters and the like).
const BOOK: i64 = 6;

/// Shorter than this is a book opened and put down again (seconds).
const SHORTEST: i64 = 10;

/// The name the list of times goes by in an event's data.
const TIMES: &str = "eventTimestamps";

/// Kobo's database on a device mounted at `root`, if it's there.
pub fn database_on(root: &Path) -> Option<PathBuf> {
    Some(root.join(".kobo/KoboReader.sqlite")).filter(|p| p.is_file())
}

/// Whether the file at `path` is Kobo's database, by its name: it has no
/// mark of its own, and a copy kept as a backup keeps the name.
pub fn is_database(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_ascii_lowercase().starts_with("koboreader"))
}

/// Every book with reading in the Kobo database at `path`, and its
/// sessions. `device` is where the Kobo it came from is mounted, when it's
/// connected: sideloaded books' files are found (and fingerprinted) there.
pub fn read(path: &Path, device: Option<&Path>) -> Result<Vec<(Document, Vec<NewSession>)>> {
    let copy = Snapshot::of(path)?;
    let conn = Connection::open(&copy.file)?;
    let result = read_from(&conn, device);
    drop(conn);
    result
}

/// Where books were each time they were closed, from the database at
/// `path`: what gives its sittings (and Kobalt's, which reads inside
/// Kobo's software and reports the same way) how far the book was, with
/// [`super::ReadingLog::mark`].
///
/// Kobo notes each closing for its own reports (`AnalyticsEvents`, a
/// `LeaveContent` with the book's title, its percent and the pages turned)
/// and forgets them once they're sent, so this is only the latest stretch:
/// none at all is ordinary, and so is a database without the table.
pub fn marks(path: &Path) -> Result<Vec<Mark>> {
    let copy = Snapshot::of(path)?;
    let conn = Connection::open(&copy.file)?;
    let have = columns(&conn, "AnalyticsEvents").unwrap_or_default();
    if !["Type", "Timestamp", "Attributes", "Metrics"].iter().all(|c| have.contains(*c)) {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT json_extract(Attributes, '$.title'), CAST(strftime('%s', Timestamp) AS INTEGER),
                CAST(json_extract(Attributes, '$.progress') AS REAL),
                CASE WHEN json_valid(Metrics) THEN CAST(json_extract(Metrics, '$.PagesTurned') AS INTEGER) END
         FROM AnalyticsEvents
         WHERE Type = 'LeaveContent' AND json_valid(Attributes)
           AND json_extract(Attributes, '$.progress') IS NOT NULL",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, Option<String>>(0)?,
            r.get::<_, Option<i64>>(1)?,
            r.get::<_, Option<f64>>(2)?,
            r.get::<_, Option<i64>>(3)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (Some(title), Some(at), Some(percent), pages) = row? else { continue };
        if title.trim().is_empty() || !(0.0..=100.0).contains(&percent) {
            continue;
        }
        let pages = pages.unwrap_or(0).clamp(0, 100_000) as u32;
        out.push(Mark { title, at, progress: percent / 100.0, pages });
    }
    Ok(out)
}

fn unrecognised(why: &str) -> Error {
    Error::Import(format!("This isn't a Kobo database Magnitide can read ({why})."))
}

fn read_from(conn: &Connection, device: Option<&Path>) -> Result<Vec<(Document, Vec<NewSession>)>> {
    for (table, needed) in [
        ("content", &["ContentID", "ContentType", "Title", "Attribution"][..]),
        ("Event", &["EventType", "ContentID", "ExtraData"][..]),
    ] {
        // Not a database at all fails here.
        let have = columns(conn, table).map_err(|_| unrecognised("not a database"))?;
        if let Some(missing) = needed.iter().find(|c| !have.contains(**c)) {
            return Err(unrecognised(&format!("it has no {table}.{missing}")));
        }
    }

    #[derive(Default)]
    struct Book {
        title: String,
        attribution: String,
        opened: Vec<i64>,
        closed: Vec<i64>,
        percent: Option<u8>,
        left_secs: Option<u32>,
        status: Option<ReadStatus>,
        finished: Option<i64>,
    }
    let mut books: BTreeMap<String, Book> = BTreeMap::new();
    // How far through the book it is: a finished one (status 2) is all the
    // way, and nothing at all is a book not begun.
    let content = columns(conn, "content")?;
    let percent = if content.contains("___PercentRead") && content.contains("ReadStatus") {
        "CASE WHEN c.ReadStatus = 2 THEN 100 WHEN c.___PercentRead > 0 THEN c.___PercentRead END"
    } else {
        "NULL"
    };
    // Kobo's own figure for the rest of a book being read (the "9 hours to
    // go" it shows), in seconds, from how fast its pages have been turned.
    let left = if content.contains("RestOfBookEstimate") && content.contains("ReadStatus") {
        "CASE WHEN c.ReadStatus = 1 AND c.RestOfBookEstimate > 0 THEN c.RestOfBookEstimate END"
    } else {
        "NULL"
    };
    // Where Kobo has the book: unread (0), being read (1) or finished (2).
    let status = if content.contains("ReadStatus") { "CAST(c.ReadStatus AS INTEGER)" } else { "NULL" };
    // When it was last finished, which Kobo keeps for a book being read
    // again too. Older software has only when a book was last read, which
    // for a finished one is as near as it says. Its times are UTC, as text.
    let finished = {
        let last_finished =
            content.contains("LastTimeFinishedReading").then_some("nullif(c.LastTimeFinishedReading, '')");
        let last_read = (content.contains("DateLastRead") && content.contains("ReadStatus"))
            .then_some("CASE WHEN c.ReadStatus = 2 THEN nullif(c.DateLastRead, '') END");
        let said: Vec<&str> = [last_finished, last_read].into_iter().flatten().collect();
        match said.as_slice() {
            [] => "NULL".to_owned(),
            said => format!("CAST(strftime('%s', coalesce({}, NULL)) AS INTEGER)", said.join(", ")),
        }
    };
    // The data is bytes, though Kobo files it as text.
    let mut stmt = conn.prepare(&format!(
        "SELECT e.ContentID, e.EventType, CAST(e.ExtraData AS BLOB), c.Title, c.Attribution, {percent}, {left},
                {status}, {finished}
         FROM Event e JOIN content c ON c.ContentID = e.ContentID AND c.ContentType = ?3
         WHERE e.EventType IN (?1, ?2)",
    ))?;
    let rows = stmt.query_map([OPENED, CLOSED, BOOK], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, Option<Vec<u8>>>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, Option<f64>>(5).unwrap_or(None),
            r.get::<_, Option<u32>>(6).unwrap_or(None),
            r.get::<_, Option<i64>>(7).unwrap_or(None),
            r.get::<_, Option<i64>>(8).unwrap_or(None),
        ))
    })?;
    for row in rows {
        let (content, kind, data, title, attribution, percent, left, status, finished) = row?;
        let Some(mut times) = data.as_deref().and_then(times) else { continue };
        times.sort_unstable();
        let book = books.entry(content).or_default();
        book.title = title.unwrap_or_default().trim().to_owned();
        book.attribution = attribution.unwrap_or_default();
        book.percent = percent.filter(|p| (0.0..=100.0).contains(p)).map(|p| p.round() as u8);
        book.left_secs = left;
        book.status = match status {
            Some(1) => Some(ReadStatus::Reading),
            Some(2) => Some(ReadStatus::Finished),
            _ => None,
        };
        // Not a time from a clock that hadn't been set.
        book.finished = finished.filter(|&at| at >= EARLIEST);
        *(if kind == OPENED { &mut book.opened } else { &mut book.closed }) = times;
    }

    let mut out = Vec::new();
    for (content, book) in books {
        let sessions = sessions(&content, &book.opened, &book.closed);
        if book.title.is_empty() || sessions.is_empty() {
            continue;
        }
        let document = Document {
            fingerprint: device.and_then(|root| on_device(root, &content)).and_then(|f| partial_md5(&f).ok()),
            title: book.title,
            authors: authors(&book.attribution),
            percent: book.percent,
            left_secs: book.left_secs,
            status: book.status,
            finished: book.finished,
        };
        out.push((document, sessions));
    }
    Ok(out)
}

/// Each opening with the closing that follows it, before the next opening.
/// An opening with none (the book is open now, or the Kobo went down with
/// it open) is left out.
fn sessions(content: &str, opened: &[i64], closed: &[i64]) -> Vec<NewSession> {
    let mut out = Vec::new();
    let mut closings = closed.iter().copied().peekable();
    for (i, &started) in opened.iter().enumerate() {
        while closings.next_if(|&c| c < started).is_some() {}
        let next = opened.get(i + 1).copied().unwrap_or(i64::MAX);
        let Some(ended) = closings.next_if(|&c| c <= next) else { continue };
        if ended - started < SHORTEST {
            continue;
        }
        out.push(NewSession {
            // Kobo names no sessions, but a book is opened once at a time.
            id: Some(format!("{content}@{started}")),
            started,
            ended,
            active_secs: ended - started,
            pages: 0,
            start_progress: None,
            end_progress: None,
        });
    }
    out
}

/// The authors in Kobo's `Attribution`: one after another with a comma
/// between, where a comma and a space is inside one name ("Clark, Tracy").
fn authors(attribution: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = attribution.chars().peekable();
    while let Some(c) = chars.next() {
        if c == ',' && chars.peek().is_some_and(|n| !n.is_whitespace()) {
            out.push(String::new());
        } else if let Some(name) = out.last_mut() {
            name.push(c);
        }
    }
    out.iter().map(|a| a.trim().to_owned()).filter(|a| !a.is_empty()).collect()
}

/// The times (seconds since the epoch) in an event's data: a `QVariantMap`
/// as `QDataStream` writes it, in which [`TIMES`] is a list of numbers.
/// Big-endian throughout: a string is its length in bytes and then UTF-16,
/// a value is its type, a byte saying whether it's null, and what it holds.
fn times(data: &[u8]) -> Option<Vec<i64>> {
    // QMetaType's numbers for the types a time has been seen as, or might be.
    const INT: u32 = 2;
    const UINT: u32 = 3;
    const LONG_LONG: u32 = 4;
    const U_LONG_LONG: u32 = 5;
    const LIST: u32 = 9;

    let mut key = u32::try_from(TIMES.len() * 2).ok()?.to_be_bytes().to_vec();
    key.extend(TIMES.encode_utf16().flat_map(u16::to_be_bytes));
    let at = data.windows(key.len()).position(|w| w == key)?;
    let mut rest = Bytes(&data[at + key.len()..]);
    if rest.kind()? != LIST {
        return None;
    }
    let count = rest.u32()? as usize;
    let mut out = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        out.push(match rest.kind()? {
            INT => i64::from(i32::from_be_bytes(rest.take()?)),
            UINT => i64::from(rest.u32()?),
            LONG_LONG | U_LONG_LONG => i64::from_be_bytes(rest.take()?),
            _ => return None,
        });
    }
    Some(out)
}

/// What's left of an event's data.
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, tail) = self.0.split_first_chunk::<N>()?;
        self.0 = tail;
        Some(*head)
    }

    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_be_bytes)
    }

    /// A value's type, past the byte that says whether it's null.
    fn kind(&mut self) -> Option<u32> {
        let kind = self.u32()?;
        self.take::<1>()?;
        Some(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::readlog::{LOCAL_READER, ReadingLog, Source};

    /// The columns of Kobo's that are read (its own tables have many more).
    const SCHEMA: &str = "
        CREATE TABLE content (ContentID TEXT NOT NULL, ContentType TEXT NOT NULL, Title TEXT, Attribution TEXT,
            ReadStatus INTEGER DEFAULT 0, ___PercentRead INTEGER DEFAULT 0, RestOfBookEstimate INTEGER DEFAULT 0,
            PRIMARY KEY (ContentID));
        CREATE TABLE Event (EventType INTEGER NOT NULL, FirstOccurrence TEXT, LastOccurrence TEXT,
            EventCount INTEGER DEFAULT 0, ContentID TEXT, ExtraData BLOB, Checksum TEXT,
            PRIMARY KEY (EventType, ContentID));";

    /// An event's data as Kobo writes it: a map with the list of times in it.
    fn data(times: &[u32]) -> Vec<u8> {
        let mut out = 1u32.to_be_bytes().to_vec();
        out.extend(((TIMES.len() * 2) as u32).to_be_bytes());
        out.extend(TIMES.encode_utf16().flat_map(u16::to_be_bytes));
        out.extend(9u32.to_be_bytes());
        out.push(0);
        out.extend((times.len() as u32).to_be_bytes());
        for t in times {
            out.extend(3u32.to_be_bytes());
            out.push(0);
            out.extend(t.to_be_bytes());
        }
        out
    }

    /// (content id, title, attribution, openings, closings)
    type Book<'a> = (&'a str, &'a str, &'a str, &'a [u32], &'a [u32]);

    fn database(path: &Path, books: &[Book]) {
        let _ = std::fs::remove_file(path);
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        for (id, title, attribution, opened, closed) in books {
            conn.execute("INSERT INTO content VALUES (?1, 6, ?2, ?3, 0, 0, 0)", (id, title, attribution)).unwrap();
            // A chapter of it, which is no book.
            conn.execute("INSERT INTO content VALUES (?1, 9, 'Chapter 1', '', 0, 0, 0)", [format!("{id}#chapter")])
                .unwrap();
            for (kind, times) in [(OPENED, opened), (CLOSED, closed)] {
                conn.execute(
                    "INSERT INTO Event (EventType, ContentID, ExtraData) VALUES (?1, ?2, ?3)",
                    (kind, id, data(times)),
                )
                .unwrap();
            }
        }
    }

    #[test]
    fn an_opening_and_its_closing_are_a_session() {
        let tmp = tempfile::tempdir().unwrap();
        let device = tmp.path().join("KOBOeReader");
        std::fs::create_dir_all(device.join(".kobo")).unwrap();
        std::fs::write(device.join("dune.epub"), "dune").unwrap();
        let db = device.join(".kobo/KoboReader.sqlite");
        database(
            &db,
            &[
                // Closed 5 seconds after the second opening; never closed after the third; open now.
                (
                    "file:///mnt/onboard/dune.epub",
                    "Dune",
                    "Frank Herbert",
                    &[1_000, 5_000, 8_000, 9_000],
                    &[1_600, 5_005, 9_900],
                ),
                ("0b1e-store-book", "Good Omens", "Terry Pratchett,Neil Gaiman", &[20_000], &[23_600]),
                ("file:///mnt/onboard/unread.epub", "Unread", "Clark, Tracy", &[], &[]),
            ],
        );
        assert_eq!(database_on(&device), Some(db.clone()));
        assert!(is_database(&db));
        // Dune is 42% through; Good Omens is finished, whatever its percent says.
        Connection::open(&db)
            .unwrap()
            .execute_batch(
                "UPDATE content SET ___PercentRead = 42, ReadStatus = 1, RestOfBookEstimate = 32515
                 WHERE Title = 'Dune';
                 UPDATE content SET ___PercentRead = 97, ReadStatus = 2, RestOfBookEstimate = 600
                 WHERE Title = 'Good Omens';",
            )
            .unwrap();

        let before = std::fs::read(&db).unwrap();
        let books = read(&db, Some(&device)).unwrap();
        assert_eq!(std::fs::read(&db).unwrap(), before, "the database itself is untouched");
        assert_eq!(books.len(), 2);

        let (dune, sessions) = books.iter().find(|(d, _)| d.title == "Dune").unwrap();
        assert_eq!(dune.fingerprint, Some(partial_md5(&device.join("dune.epub")).unwrap()));
        let spans: Vec<(i64, i64, i64)> = sessions.iter().map(|s| (s.started, s.ended, s.active_secs)).collect();
        assert_eq!(spans, [(1_000, 1_600, 600), (9_000, 9_900, 900)]);
        assert_eq!(sessions[0].id.as_deref(), Some("file:///mnt/onboard/dune.epub@1000"));

        let (omens, sessions) = books.iter().find(|(d, _)| d.title == "Good Omens").unwrap();
        assert_eq!((omens.fingerprint.as_deref(), sessions.len()), (None, 1));
        assert_eq!(omens.authors, ["Terry Pratchett", "Neil Gaiman"]);
        assert_eq!((dune.percent, omens.percent), (Some(42), Some(100)));
        // Kobo's own "to go", for the one still being read.
        assert_eq!((dune.left_secs, omens.left_secs), (Some(32_515), None));
        assert_eq!(authors("Clark, Tracy"), ["Clark, Tracy"]);
    }

    #[test]
    fn a_sitting_ends_where_kobo_noted_the_book_was_closed() {
        use crate::readlog::{LOCAL_READER, ReadingLog, Source};

        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("KoboReader.sqlite");
        database(&db, &[("store-book", "Dune", "Frank Herbert", &[1_000, 9_000], &[1_600, 9_900])]);
        // No such table (an older Kobo, or a backup without it): nothing to say.
        assert_eq!(marks(&db).unwrap(), []);
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE AnalyticsEvents (Id TEXT, Type TEXT, Timestamp TEXT, Attributes TEXT, Metrics TEXT);",
        )
        .unwrap();
        let event = |kind: &str, at: i64, title: &str, percent: &str, pages: i64| {
            conn.execute(
                "INSERT INTO AnalyticsEvents VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%SZ', ?3, 'unixepoch'), ?4, ?5)",
                (
                    format!("{kind}{at}"),
                    kind,
                    at,
                    format!(r#"{{"title": "{title}","author": "Frank Herbert","progress": "{percent}"}}"#),
                    format!(r#"{{"PagesTurned": {pages},"SecondsRead": 600}}"#),
                ),
            )
            .unwrap();
        };
        // What an opening says of the progress isn't to be trusted, and isn't read.
        event("OpenContent", 1_000, "Dune", "50", 0);
        event("LeaveContent", 1_604, "Dune", "5", 18);
        event("LeaveContent", 9_903, "dune ", "12", 30);
        // A book with no sitting in the log, and a closing with nothing to say.
        event("LeaveContent", 3_000, "Solaris", "40", 9);
        conn.execute(
            "INSERT INTO AnalyticsEvents VALUES ('x', 'LeaveContent', '2026-01-01T00:00:00Z', 'nope', '')",
            [],
        )
        .unwrap();
        drop(conn);
        assert_eq!(marks(&db).unwrap().len(), 3);

        let mut log = ReadingLog::open(&tmp.path().join("log.sqlite")).unwrap();
        log.import(LOCAL_READER, Source::Kobo, None, &read(&db, None).unwrap()).unwrap();
        assert_eq!(log.mark(LOCAL_READER, &marks(&db).unwrap()).unwrap(), 2);
        let told = |log: &ReadingLog| -> Vec<(Source, Option<f64>, Option<f64>, u32)> {
            log.sessions(LOCAL_READER)
                .unwrap()
                .iter()
                .map(|s| (s.source, s.start_progress, s.end_progress, s.pages))
                .collect()
        };
        // The second sitting began where the first was left.
        assert_eq!(told(&log), [(Source::Kobo, None, Some(0.05), 18), (Source::Kobo, Some(0.05), Some(0.12), 30)]);

        // Kobo has sent its notes off and forgotten them: what was learned stays.
        Connection::open(&db).unwrap().execute("DELETE FROM AnalyticsEvents", []).unwrap();
        log.import(LOCAL_READER, Source::Kobo, None, &read(&db, None).unwrap()).unwrap();
        assert_eq!(log.mark(LOCAL_READER, &marks(&db).unwrap()).unwrap(), 0);
        assert_eq!(told(&log)[1], (Source::Kobo, Some(0.05), Some(0.12), 30));

        // Kobalt's own account of the second sitting takes its place, and keeps what Kobo knew of it.
        let (dune, _) = read(&db, None).unwrap().remove(0);
        let kobalts = NewSession {
            id: Some("k-1".into()),
            started: 9_010,
            ended: 9_890,
            active_secs: 700,
            pages: 0,
            start_progress: None,
            end_progress: None,
        };
        log.import(LOCAL_READER, Source::Kobalt, None, &[(dune, vec![kobalts])]).unwrap();
        assert_eq!(told(&log), [(Source::Kobo, None, Some(0.05), 18), (Source::Kobalt, Some(0.05), Some(0.12), 30)]);
    }

    #[test]
    fn where_kobo_has_a_book_and_when_it_was_finished() {
        use chrono::{TimeZone, Utc};
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("KoboReader.sqlite");
        database(
            &db,
            &[
                ("a", "Dune", "Frank Herbert", &[1_000], &[1_600]),
                ("b", "Emma", "Jane Austen", &[2_000], &[2_600]),
                ("c", "Hyperion", "Dan Simmons", &[3_000], &[3_600]),
                ("d", "Ulysses", "James Joyce", &[4_000], &[4_600]),
            ],
        );
        let change = |sql: &str| Connection::open(&db).unwrap().execute_batch(sql).unwrap();
        let stands = || -> Vec<(String, Option<ReadStatus>, Option<i64>)> {
            read(&db, None).unwrap().into_iter().map(|(d, _)| (d.title, d.status, d.finished)).collect()
        };
        let at = |day, hour| Utc.with_ymd_and_hms(2026, 12, day, hour, 0, 0).unwrap().timestamp();
        let book = |title: &str, status, finished| (title.to_owned(), status, finished);
        use ReadStatus::{Finished, Reading};

        // Finished, being read, unread; and nothing of when, in a database that doesn't keep it.
        change(
            "UPDATE content SET ReadStatus = 2 WHERE ContentID IN ('a', 'd'); UPDATE content SET ReadStatus = 1 WHERE ContentID = 'b'",
        );
        assert_eq!(
            stands(),
            [
                book("Dune", Some(Finished), None),
                book("Emma", Some(Reading), None),
                book("Hyperion", None, None),
                book("Ulysses", Some(Finished), None),
            ]
        );

        // When a finished book was last read is as near as older software says.
        change(
            "ALTER TABLE content ADD COLUMN DateLastRead TEXT;
             UPDATE content SET DateLastRead = '2026-12-20T21:00:00Z' WHERE ContentID IN ('a', 'b')",
        );
        assert_eq!(stands()[..2], [book("Dune", Some(Finished), Some(at(20, 21))), book("Emma", Some(Reading), None)]);

        // Newer software says when: for a book being read again too, and
        // not from a clock that hadn't been set.
        change(
            "ALTER TABLE content ADD COLUMN LastTimeFinishedReading TEXT;
             UPDATE content SET LastTimeFinishedReading = '2026-12-19T10:00:00.000' WHERE ContentID = 'a';
             UPDATE content SET LastTimeFinishedReading = '2026-12-03T08:00:00Z' WHERE ContentID = 'b';
             UPDATE content SET LastTimeFinishedReading = '' WHERE ContentID = 'c';
             UPDATE content SET LastTimeFinishedReading = '2000-01-01T00:00:00Z' WHERE ContentID = 'd'",
        );
        assert_eq!(
            stands(),
            [
                book("Dune", Some(Finished), Some(at(19, 10))),
                book("Emma", Some(Reading), Some(at(3, 8))),
                book("Hyperion", None, None),
                book("Ulysses", Some(Finished), None),
            ]
        );
    }

    #[test]
    fn kobalts_account_of_the_same_reading_is_the_one_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("KoboReader.sqlite");
        database(&db, &[("store-book", "Dune", "Frank Herbert", &[1_000, 5_000, 9_000], &[1_600, 5_400, 9_900])]);
        let kobo = read(&db, None).unwrap();
        let dune = Document::named(None, "Dune".into(), vec!["Frank Herbert".into()]);
        let kobalt = |id: &str, started, ended| NewSession {
            id: Some(id.into()),
            started,
            ended,
            active_secs: 60,
            pages: 0,
            start_progress: None,
            end_progress: None,
        };
        let spans = |log: &ReadingLog| -> Vec<(Source, i64)> {
            log.sessions(LOCAL_READER).unwrap().iter().map(|s| (s.source, s.started)).collect()
        };

        // Kobalt's first, then Kobo's: the one Kobalt has too isn't taken.
        let mut log = ReadingLog::in_memory().unwrap();
        log.import(LOCAL_READER, Source::Kobalt, None, &[(dune.clone(), vec![kobalt("{a}", 4_990, 5_500)])]).unwrap();
        log.import(LOCAL_READER, Source::Kobo, None, &kobo).unwrap();
        assert_eq!(spans(&log), [(Source::Kobo, 1_000), (Source::Kobalt, 4_990), (Source::Kobo, 9_000)]);
        // Again changes nothing.
        assert_eq!(log.import(LOCAL_READER, Source::Kobo, None, &kobo).unwrap().added, 0);
        assert_eq!(log.sessions(LOCAL_READER).unwrap().len(), 3);

        // Kobo's first, then Kobalt's: Kobo's gives way.
        let mut log = ReadingLog::in_memory().unwrap();
        assert_eq!(log.import(LOCAL_READER, Source::Kobo, None, &kobo).unwrap().added, 3);
        log.import(LOCAL_READER, Source::Kobalt, None, &[(dune, vec![kobalt("{a}", 4_990, 5_500)])]).unwrap();
        assert_eq!(spans(&log), [(Source::Kobo, 1_000), (Source::Kobalt, 4_990), (Source::Kobo, 9_000)]);
    }

    #[test]
    fn other_files_and_other_data_are_refused_or_passed_over() {
        let tmp = tempfile::tempdir().unwrap();
        let other = tmp.path().join("other.sqlite");
        Connection::open(&other).unwrap().execute_batch("CREATE TABLE content (ContentID TEXT);").unwrap();
        assert!(!is_database(&other));
        assert!(read(&other, None).unwrap_err().to_string().contains("no content.ContentType"));
        let text = tmp.path().join("KoboReader.sqlite");
        std::fs::write(&text, "not a database").unwrap();
        assert!(read(&text, None).unwrap_err().to_string().contains("isn't a Kobo database"));

        assert_eq!(times(&data(&[7, 9])), Some(vec![7, 9]));
        assert_eq!(times(&data(&[])), Some(vec![]));
        assert_eq!(times(b"nothing of the kind"), None);
        // Cut short.
        let whole = data(&[7, 9]);
        assert_eq!(times(&whole[..whole.len() - 2]), None);
    }
}
