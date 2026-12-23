//! KOReader's reading statistics (`settings/statistics.sqlite3`, kept by its
//! statistics plugin), as sessions.
//!
//! KOReader records every page shown: the book, the page, when, and for how
//! long (`page_stat_data`), and names the book by its fingerprint of the
//! file (`book.md5`, see [`crate::fingerprint`]). A session here is a run of
//! those pages with no more than [`GAP`] between one page's end and the
//! next one's start.
//!
//! The file is never opened where it is: it's copied (with a write-ahead
//! log beside it, if there is one) and the copy is read, so nothing on the
//! device changes and nothing KOReader is doing is in the way.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::{Document, NewSession};
use crate::error::{Error, Result};

/// Longer than this between pages, and it's another sitting (seconds).
const GAP: i64 = 10 * 60;

/// The statistics schema that brought `page_stat_data` (KOReader names its
/// schema versions by date). Older files keep reading another way.
const OLDEST_SCHEMA: i64 = 20_201_010;

/// Where KOReader keeps its settings on the devices it's installed on,
/// relative to the device's root.
const SETTINGS: &[&str] = &[
    ".adds/koreader/settings",        // Kobo
    "koreader/settings",              // Kindle, and Android's storage
    "applications/koreader/settings", // PocketBook
    ".kobo/koreader/settings",
];

/// KOReader's statistics file on a device mounted at `root`, if it's there.
pub fn statistics_on(root: &Path) -> Option<PathBuf> {
    SETTINGS.iter().map(|dir| root.join(dir).join("statistics.sqlite3")).find(|p| p.is_file())
}

/// Every book with reading in the statistics file at `path`, and its sessions.
pub fn read(path: &Path) -> Result<Vec<(Document, Vec<NewSession>)>> {
    let copy = Copy::of(path)?;
    let conn = Connection::open(&copy.file)?;
    let result = read_from(&conn);
    drop(conn);
    result
}

/// A private copy of the statistics file, removed when dropped.
struct Copy {
    dir: PathBuf,
    file: PathBuf,
}

impl Copy {
    fn of(path: &Path) -> Result<Self> {
        let dir = std::env::temp_dir().join(format!("magnitide-statistics-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir)?;
        let copy = Self { file: dir.join("statistics.sqlite3"), dir };
        std::fs::copy(path, &copy.file)?;
        // What KOReader committed but hasn't folded into the file yet.
        let mut wal = path.as_os_str().to_owned();
        wal.push("-wal");
        if Path::new(&wal).is_file() {
            std::fs::copy(&wal, copy.dir.join("statistics.sqlite3-wal"))?;
        }
        Ok(copy)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn unrecognised(why: &str) -> Error {
    Error::Import(format!("This isn't a KOReader statistics file Magnitide can read ({why})."))
}

fn read_from(conn: &Connection) -> Result<Vec<(Document, Vec<NewSession>)>> {
    // Not a database at all fails here.
    let version: i64 =
        conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(|_| unrecognised("not a database"))?;
    for (table, columns) in [
        ("book", &["id", "title", "authors", "md5"][..]),
        ("page_stat_data", &["id_book", "page", "start_time", "duration", "total_pages"][..]),
    ] {
        let mut stmt = conn.prepare("SELECT name FROM pragma_table_info(?1)")?;
        let have: HashSet<String> = stmt.query_map([table], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        if let Some(missing) = columns.iter().find(|c| !have.contains(**c)) {
            return Err(unrecognised(&if version < OLDEST_SCHEMA {
                format!("its format, {version}, is from before KOReader 2020.10")
            } else {
                format!("format {version} has no {table}.{missing}")
            }));
        }
    }

    let mut books: BTreeMap<i64, Document> = BTreeMap::new();
    let mut stmt = conn.prepare("SELECT id, title, authors, md5 FROM book")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
        ))
    })?;
    for row in rows {
        let (id, title, authors, md5) = row?;
        // KOReader writes "N/A" for a book that names no author; several are one per line.
        let authors = authors
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|a| !a.is_empty() && *a != "N/A")
            .map(str::to_owned)
            .collect();
        books.insert(
            id,
            Document {
                fingerprint: md5.map(|m| m.trim().to_ascii_lowercase()).filter(|m| !m.is_empty()),
                title: title.unwrap_or_default().trim().to_owned(),
                authors,
            },
        );
    }

    let mut sessions: BTreeMap<i64, Vec<NewSession>> = BTreeMap::new();
    let mut stmt = conn.prepare(
        "SELECT id_book, page, start_time, duration, total_pages FROM page_stat_data
         WHERE duration > 0 AND start_time > 0 ORDER BY id_book, start_time, page",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?))
    })?;
    let mut open: Option<(i64, Sitting)> = None;
    for row in rows {
        let (book, page, start, duration, total) = row?;
        match &mut open {
            Some((b, sitting)) if *b == book && start - sitting.ended <= GAP => {
                sitting.add(page, start, duration, total)
            }
            _ => {
                if let Some((b, done)) = open.take() {
                    sessions.entry(b).or_default().push(done.finish());
                }
                open = Some((book, Sitting::starting(page, start, duration, total)));
            }
        }
    }
    if let Some((b, done)) = open {
        sessions.entry(b).or_default().push(done.finish());
    }

    Ok(sessions.into_iter().filter_map(|(book, sessions)| Some((books.remove(&book)?, sessions))).collect())
}

/// A session being put together from its pages.
struct Sitting {
    started: i64,
    ended: i64,
    active: i64,
    pages: HashSet<i64>,
    start_progress: Option<f64>,
    end_progress: Option<f64>,
}

impl Sitting {
    fn starting(page: i64, start: i64, duration: i64, total: i64) -> Self {
        Self {
            started: start,
            ended: start + duration,
            active: duration,
            pages: HashSet::from([page]),
            // Before the first page was read, and after the last.
            start_progress: through(page - 1, total),
            end_progress: through(page, total),
        }
    }

    fn add(&mut self, page: i64, start: i64, duration: i64, total: i64) {
        self.ended = self.ended.max(start + duration);
        self.active += duration;
        self.pages.insert(page);
        self.end_progress = through(page, total);
    }

    fn finish(self) -> NewSession {
        NewSession {
            started: self.started,
            ended: self.ended,
            // Pages timed over one another (a clock set back) can't add up to more than the sitting.
            active_secs: self.active.min(self.ended - self.started),
            pages: self.pages.len() as u32,
            start_progress: self.start_progress,
            end_progress: self.end_progress,
        }
    }
}

/// How far `page` of `total` is through a book, 0–1.
fn through(page: i64, total: i64) -> Option<f64> {
    (total > 0).then(|| (page as f64 / total as f64).clamp(0.0, 1.0))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// KOReader's own schema (statistics.koplugin, schema 20221111), without its views.
    pub(crate) const SCHEMA: &str = "
        CREATE TABLE book (
            id integer PRIMARY KEY autoincrement, title text, authors text, notes integer,
            last_open integer, highlights integer, pages integer, series text, language text,
            md5 text, total_read_time integer, total_read_pages integer
        );
        CREATE UNIQUE INDEX book_title_authors_md5 ON book(title, authors, md5);
        CREATE TABLE page_stat_data (
            id_book integer, page integer NOT NULL DEFAULT 0, start_time integer NOT NULL DEFAULT 0,
            duration integer NOT NULL DEFAULT 0, total_pages integer NOT NULL DEFAULT 0,
            UNIQUE (id_book, page, start_time), FOREIGN KEY(id_book) REFERENCES book(id)
        );
        PRAGMA user_version = 20221111;";

    /// A statistics file with `books` (title, authors, md5) and `pages`
    /// (book number from 1, page, start, duration, total pages).
    pub(crate) fn statistics(path: &Path, books: &[(&str, &str, Option<&str>)], pages: &[(i64, i64, i64, i64, i64)]) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        for (title, authors, md5) in books {
            conn.execute("INSERT INTO book (title, authors, md5) VALUES (?1, ?2, ?3)", (title, authors, md5)).unwrap();
        }
        for p in pages {
            conn.execute("INSERT INTO page_stat_data VALUES (?1, ?2, ?3, ?4, ?5)", *p).unwrap();
        }
    }

    #[test]
    fn pages_become_sessions_split_at_long_gaps() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("statistics.sqlite3");
        statistics(
            &path,
            &[
                ("Dune", "Frank Herbert", Some("ABC123")),
                ("Good Omens", "Terry Pratchett\nNeil Gaiman", None),
                ("Never Opened", "N/A", Some("fff")),
            ],
            &[
                // An evening with Dune: three pages, one read twice.
                (1, 10, 1_000, 60, 100),
                (1, 11, 1_060, 90, 100),
                (1, 10, 1_200, 30, 100),
                // Just inside the gap: the same sitting.
                (1, 12, 1_230 + GAP, 40, 100),
                // Past it: another.
                (1, 13, 1_230 + GAP + 40 + GAP + 1, 50, 100),
                // Another book meanwhile, its length unknown.
                (2, 5, 1_100, 20, 0),
                // Nothing KOReader counted.
                (2, 6, 1_120, 0, 0),
            ],
        );
        let before = std::fs::read(&path).unwrap();
        let books = read(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before, "the file itself is untouched");
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1, "and nothing is left beside it");

        assert_eq!(books.len(), 2);
        let (dune, sittings) = &books[0];
        assert_eq!(
            dune,
            &Document {
                fingerprint: Some("abc123".into()),
                title: "Dune".into(),
                authors: vec!["Frank Herbert".into()]
            }
        );
        assert_eq!(
            sittings,
            &[
                NewSession {
                    started: 1_000,
                    ended: 1_230 + GAP + 40,
                    active_secs: 220,
                    pages: 3,
                    start_progress: Some(0.09),
                    end_progress: Some(0.12),
                },
                NewSession {
                    started: 1_230 + GAP + 40 + GAP + 1,
                    ended: 1_230 + GAP + 40 + GAP + 51,
                    active_secs: 50,
                    pages: 1,
                    start_progress: Some(0.12),
                    end_progress: Some(0.13),
                },
            ]
        );
        let (omens, sittings) = &books[1];
        assert_eq!((omens.fingerprint.as_deref(), omens.authors.len()), (None, 2));
        assert_eq!((sittings.len(), sittings[0].active_secs, sittings[0].end_progress), (1, 20, None));
    }

    #[test]
    fn other_files_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let text = tmp.path().join("notes.sqlite3");
        std::fs::write(&text, "not a database at all").unwrap();
        assert!(read(&text).is_err());

        // A database, but not KOReader's statistics (or from before page_stat_data).
        let old = tmp.path().join("old.sqlite3");
        let conn = Connection::open(&old).unwrap();
        conn.execute_batch(
            "CREATE TABLE book (id integer, title text, authors text, md5 text);
             CREATE TABLE page_stat (id_book integer, page integer, start_time integer, period integer);
             PRAGMA user_version = 20200101;",
        )
        .unwrap();
        drop(conn);
        let err = read(&old).unwrap_err().to_string();
        assert!(err.contains("before KOReader 2020.10"), "{err}");
        assert!(read(&tmp.path().join("missing.sqlite3")).is_err());
    }

    #[test]
    fn finds_the_file_on_a_device() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(statistics_on(tmp.path()), None);
        let settings = tmp.path().join(".adds/koreader/settings");
        std::fs::create_dir_all(&settings).unwrap();
        std::fs::write(settings.join("statistics.sqlite3"), "").unwrap();
        assert_eq!(statistics_on(tmp.path()), Some(settings.join("statistics.sqlite3")));
    }
}
