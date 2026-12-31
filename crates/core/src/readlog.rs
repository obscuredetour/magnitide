//! The reading log: when books were read and for how long, gathered from
//! the reading software on e-readers. It's the app's, not any library's (as
//! synced positions are), in a small database of its own, so it outlives a
//! library switch and holds reading of books no library has.
//!
//! The unit is a session: one sitting with one book. Each kind of reader
//! records reading its own way, so each has an importer that turns what it
//! keeps into sessions ([`koreader`] puts them together from KOReader's
//! page-by-page statistics; [`kobalt`] takes the sessions Kobalt keeps;
//! [`kobo`] reads when Kobo's own software opened and closed each book). A
//! book is known by KOReader's fingerprint of the file that was opened
//! ([`crate::fingerprint`]) where there is one, whichever reader it was,
//! with its title and authors kept beside it for books no fingerprint finds.
//!
//! Importing the same file again changes nothing, and reading a device has
//! since forgotten stays: an import replaces only the session a reader
//! names again, or, from a reader that names none, the stored sessions that
//! overlap the ones it brings (a sitting that went on after the last import
//! is the same sitting, longer).
//!
//! Reading is somebody's. The log keeps each reader's apart: a book, how
//! far through it is and its sittings all belong to one [`Reader`]. The log
//! isn't any library's, so a reader is known by name, the name a library's
//! `users` row has: [`LOCAL_READER`] is "local", whoever uses this computer,
//! as [`crate::LOCAL_USER`] is in a library. Others are the people who sign
//! in to the library server under a name of their own.
//!
//! Beside its sittings a book has where its reader says it stands
//! ([`ReadStatus`]) and when it was last finished, from the readers that
//! say: Kobo's software keeps both with the book, and KOReader in a file
//! beside each book ([`sidecar`]), not in its statistics. And the passages
//! its reader marked in it, with what they wrote about them ([`highlights`]).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use magnitide_catalog::matching::{author_similarity, normalize_title};
use magnitide_catalog::{BookId, Catalog};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::error::Result;

pub mod highlights;
pub mod kobalt;
pub mod kobo;
pub mod koreader;
mod lua;
mod position;
pub mod sidecar;

/// The store's schema version (`PRAGMA user_version`).
const SCHEMA: i64 = 7;

pub type ReaderId = i64;

/// Whoever uses this computer: the reader everything belongs to unless it
/// came from someone else (named "local", like a library's [`crate::LOCAL_USER`]).
pub const LOCAL_READER: ReaderId = 1;

/// The longest name a reader can have: a sign-in name, not a sentence.
const MAX_READER_NAME: usize = 64;

/// Someone whose reading the log keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Reader {
    pub id: ReaderId,
    /// The name they sign in to the library server with; "local" for [`LOCAL_READER`].
    pub name: String,
}

/// The start of 2007 (UTC), before any of these readers existed. A session
/// from earlier was timed by a clock that hadn't been set: a new device
/// starts at its firmware's date until it first goes online.
pub const EARLIEST: i64 = 1_167_609_600;

/// Leave out what an unset clock timed (see [`EARLIEST`]): it's reading, but
/// not from when it says, and a year 2000 in the log helps no one.
pub fn without_unset_clock(books: Vec<(Document, Vec<NewSession>)>) -> Vec<(Document, Vec<NewSession>)> {
    books
        .into_iter()
        .map(|(document, sessions)| (document, sessions.into_iter().filter(|s| s.started >= EARLIEST).collect()))
        .collect()
}

/// What recorded a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum Source {
    KoReader,
    Kobalt,
    /// Kobo's own software.
    Kobo,
}

impl Source {
    fn as_str(self) -> &'static str {
        match self {
            Source::KoReader => "koreader",
            Source::Kobalt => "kobalt",
            Source::Kobo => "kobo",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "koreader" => Some(Source::KoReader),
            "kobalt" => Some(Source::Kobalt),
            "kobo" => Some(Source::Kobo),
            _ => None,
        }
    }
}

/// Where a reader says a book stands. A book it says nothing of (or calls
/// unread) has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "kebab-case")]
pub enum ReadStatus {
    Reading,
    Finished,
    /// Put aside (KOReader's "On hold").
    OnHold,
}

impl ReadStatus {
    fn as_str(self) -> &'static str {
        match self {
            ReadStatus::Reading => "reading",
            ReadStatus::Finished => "finished",
            ReadStatus::OnHold => "on-hold",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "reading" => Some(ReadStatus::Reading),
            "finished" => Some(ReadStatus::Finished),
            "on-hold" => Some(ReadStatus::OnHold),
            _ => None,
        }
    }
}

/// A book as a reader names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Document {
    /// The reader's fingerprint of the file, if it keeps one.
    pub fingerprint: Option<String>,
    pub title: String,
    pub authors: Vec<String>,
    /// How far through it the reader last was (0–100), where it says.
    pub percent: Option<u8>,
    /// How long the reader itself reckons the rest will take (seconds),
    /// where it keeps such a figure.
    pub left_secs: Option<u32>,
    /// Where the reader says it stands, where it says.
    pub status: Option<ReadStatus>,
    /// When it was last finished (seconds since the epoch), where the
    /// reader says: a book being read again keeps the last time.
    pub finished: Option<i64>,
}

impl Document {
    /// A book by its names alone, with nothing said of how far it is.
    pub fn named(fingerprint: Option<String>, title: String, authors: Vec<String>) -> Self {
        Self { fingerprint, title, authors, percent: None, left_secs: None, status: None, finished: None }
    }
}

/// Where a book stands, as a reader notes it apart from its sittings (see
/// [`ReadingLog::note`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    /// The reader's fingerprint of the file, if it's known.
    pub fingerprint: Option<String>,
    /// The book's title, as the reader has it.
    pub title: String,
    pub status: ReadStatus,
    /// When it was finished (seconds since the epoch), for a finished book
    /// whose reader says when.
    pub finished: Option<i64>,
}

/// One sitting with a book, as an importer made it.
#[derive(Debug, Clone, PartialEq)]
pub struct NewSession {
    /// The reader's own name for the session, where it gives each one (a
    /// session seen again is then that one, whatever else changed).
    pub id: Option<String>,
    /// Seconds since the epoch (UTC).
    pub started: i64,
    pub ended: i64,
    /// Time spent on pages, which leaves out the pauses between them.
    pub active_secs: i64,
    /// Different pages read.
    pub pages: u32,
    /// 0–1 through the book, where the reader knew its length.
    pub start_progress: Option<f64>,
    pub end_progress: Option<f64>,
}

/// Where a book was when it was closed, noted apart from the sittings.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// The book's title, as the reader has it.
    pub title: String,
    /// Seconds since the epoch (UTC).
    pub at: i64,
    /// 0–1 through the book.
    pub progress: f64,
    /// Pages turned since it was opened.
    pub pages: u32,
}

/// A stored book. Where it stands and when it was finished are as its
/// reading software says, unless whoever read it has said they finished it
/// ([`ReadingLog::say_finished`]): then it's finished, and when they say.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredDocument {
    pub id: i64,
    pub document: Document,
    /// When they said they finished it (seconds since the epoch), if they have.
    pub said_finished: Option<i64>,
}

/// A finished time more than this long (seconds) after a book was last read
/// is when it was marked finished, not when it was read to its end: reading
/// software dates a book from the mark, which can come weeks later (the
/// book opened again to clear it away). Up to this, it's taken as given: the
/// last pages can go by in a sitting too short to be logged.
const MARKED_LATER: i64 = 2 * 86_400;

/// This much reading (seconds) after someone said they finished a book,
/// and they're reading it again: less is a look at it.
const AGAIN: i64 = 300;

/// A book its reader has at least this far (0–100) is at its end: reading
/// there after it was finished is the pages after the story (a preview of
/// the next book, say), not the book again.
const AT_ITS_END: u8 = 90;

/// Where a book stands and when it was last finished, given what its
/// reading software says (`theirs`), how far it has the book, when whoever
/// read it said they finished it, and how long it was read after that.
///
/// Their word stands over the software's, which often never hears of it (a
/// book left at 99%, before the pages after its end). It gives way once the
/// book is being read again: to the software's "finished" with a later
/// time, or to its "reading" away from the book's end.
fn standing(
    theirs: (Option<ReadStatus>, Option<i64>),
    percent: Option<u8>,
    said: Option<i64>,
    read_since: i64,
) -> (Option<ReadStatus>, Option<i64>) {
    let Some(said) = said else { return theirs };
    let (status, finished) = theirs;
    let again =
        read_since >= AGAIN && (status == Some(ReadStatus::Finished) || !percent.is_some_and(|p| p >= AT_ITS_END));
    if again { (status, finished.max(Some(said))) } else { (Some(ReadStatus::Finished), Some(said)) }
}

/// A stored session.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Session {
    /// The stored book it belongs to.
    pub document: i64,
    pub source: Source,
    /// The e-reader's name, if known.
    pub device: Option<String>,
    /// Seconds since the epoch (UTC).
    pub started: i64,
    pub ended: i64,
    pub active_secs: i64,
    pub pages: u32,
    pub start_progress: Option<f64>,
    pub end_progress: Option<f64>,
}

/// What an import brought.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct LogImport {
    /// Books with reading in what was imported.
    pub books: usize,
    /// Sessions in what was imported.
    pub sessions: usize,
    /// How many of those the log didn't have yet.
    pub added: usize,
}

pub struct ReadingLog {
    conn: Connection,
}

impl ReadingLog {
    /// Open the log at `path`, creating it if it isn't there.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Self::prepare(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", true)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA {
            return Err(crate::Error::Import(format!(
                "the reading log was written by a newer Magnitide (version {version}); update Magnitide to read it"
            )));
        }
        if version == 0 {
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE documents (
                     id          INTEGER PRIMARY KEY,
                     -- The reader's fingerprint of the file; '' when it gave none.
                     fingerprint TEXT NOT NULL,
                     title       TEXT NOT NULL,
                     -- One per line.
                     authors     TEXT NOT NULL
                 ) STRICT;
                 CREATE INDEX documents_fingerprint ON documents (fingerprint);
                 CREATE TABLE sessions (
                     id             INTEGER PRIMARY KEY,
                     document_id    INTEGER NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
                     source         TEXT NOT NULL,
                     -- The reader's own id for the session, if it has one.
                     external_id    TEXT,
                     device         TEXT,
                     -- Seconds since the epoch.
                     started        INTEGER NOT NULL,
                     ended          INTEGER NOT NULL,
                     active_secs    INTEGER NOT NULL,
                     pages          INTEGER NOT NULL,
                     start_progress REAL,
                     end_progress   REAL
                 ) STRICT;
                 CREATE INDEX sessions_started ON sessions (started);
                 CREATE INDEX sessions_document ON sessions (document_id, started);
                 CREATE UNIQUE INDEX sessions_external ON sessions (source, external_id)
                     WHERE external_id IS NOT NULL;
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?;
        }
        if version < 2 {
            conn.execute_batch(
                "BEGIN;
                 -- How far through the book its reader last was, 0 to 100.
                 ALTER TABLE documents ADD COLUMN percent INTEGER;
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?;
        }
        if version < 3 {
            conn.execute_batch(
                "BEGIN;
                 -- How long the reader reckons the rest of the book will take, in seconds.
                 ALTER TABLE documents ADD COLUMN left_secs INTEGER;
                 PRAGMA user_version = 3;
                 COMMIT;",
            )?;
        }
        if version < 4 {
            // Sessions an unset clock timed are no longer taken in (see
            // EARLIEST): out with the ones that were, and books left with none.
            conn.execute_batch(&format!(
                "BEGIN;
                 DELETE FROM sessions WHERE started < {EARLIEST};
                 DELETE FROM documents WHERE id NOT IN (SELECT document_id FROM sessions);
                 PRAGMA user_version = 4;
                 COMMIT;"
            ))?;
        }
        if version < 5 {
            // Whose reading it is. Everything from before is the local
            // reader's. A book is one reader's (how far through it is
            // theirs), and its sittings are theirs through it. The column
            // has no REFERENCES: SQLite won't add one with a default while
            // foreign keys are on, so `remove_reader` takes the books itself.
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE readers (
                     id   INTEGER PRIMARY KEY,
                     -- The name they sign in to the library server with.
                     name TEXT NOT NULL UNIQUE COLLATE NOCASE
                 ) STRICT;
                 INSERT INTO readers (id, name) VALUES (1, 'local');
                 ALTER TABLE documents ADD COLUMN reader_id INTEGER NOT NULL DEFAULT 1;
                 DROP INDEX documents_fingerprint;
                 CREATE INDEX documents_reader ON documents (reader_id, fingerprint);
                 PRAGMA user_version = 5;
                 COMMIT;",
            )?;
        }
        if version < 6 {
            conn.execute_batch(
                "BEGIN;
                 -- Where the reader says the book stands: 'reading', 'finished' or 'on-hold'.
                 ALTER TABLE documents ADD COLUMN status TEXT;
                 -- When the reader says it was last finished, in seconds since the epoch.
                 ALTER TABLE documents ADD COLUMN finished INTEGER;
                 -- When whoever read it says they finished it (in Magnitide), likewise.
                 ALTER TABLE documents ADD COLUMN said_finished INTEGER;
                 PRAGMA user_version = 6;
                 COMMIT;",
            )?;
        }
        if version < 7 {
            // The passages marked in a book and what was written about them
            // (see `highlights`).
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE highlights (
                     id          INTEGER PRIMARY KEY,
                     document_id INTEGER NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
                     source      TEXT NOT NULL,
                     -- The reader's own name for it, or what stands for one.
                     external_id TEXT NOT NULL,
                     device      TEXT,
                     -- The passage marked; '' for a note on its own.
                     text        TEXT NOT NULL,
                     note        TEXT,
                     chapter     TEXT,
                     -- Where in the book it is, 0 to 1, to put a book's in order by.
                     position    REAL,
                     -- Seconds since the epoch; when it was made isn't always known.
                     made        INTEGER,
                     changed     INTEGER
                 ) STRICT;
                 CREATE UNIQUE INDEX highlights_external ON highlights (document_id, source, external_id);
                 PRAGMA user_version = 7;
                 COMMIT;",
            )?;
        }
        Ok(Self { conn })
    }

    /// Everyone the log keeps reading for: the local reader first, then by name.
    pub fn readers(&self) -> Result<Vec<Reader>> {
        let mut stmt = self.conn.prepare("SELECT id, name FROM readers ORDER BY id != ?1, name")?;
        let rows = stmt.query_map([LOCAL_READER], |r| Ok(Reader { id: r.get(0)?, name: r.get(1)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The reader who goes by `name` (whatever its case), if there is one.
    pub fn reader_named(&self, name: &str) -> Result<Option<Reader>> {
        Ok(self
            .conn
            .query_row("SELECT id, name FROM readers WHERE name = ?1", [name.trim()], |r| {
                Ok(Reader { id: r.get(0)?, name: r.get(1)? })
            })
            .optional()?)
    }

    /// Start keeping a reader's reading apart, under the name they sign in with.
    pub fn add_reader(&mut self, name: &str) -> Result<Reader> {
        let name = name.trim();
        if name.is_empty() {
            return Err(crate::Error::InvalidName("a reader needs a name".into()));
        }
        if name.chars().count() > MAX_READER_NAME {
            return Err(crate::Error::InvalidName(format!(
                "a reader's name can be {MAX_READER_NAME} characters at most"
            )));
        }
        if let Some(taken) = self.reader_named(name)? {
            return Err(crate::Error::InvalidName(if taken.id == LOCAL_READER {
                format!("\"{}\" is this computer's own reader", taken.name)
            } else {
                format!("there's already a reader called \"{}\"", taken.name)
            }));
        }
        self.conn.execute("INSERT INTO readers (name) VALUES (?1)", [name])?;
        Ok(Reader { id: self.conn.last_insert_rowid(), name: name.to_owned() })
    }

    /// Forget a reader, and all the log holds of their reading. The local
    /// reader stays. Returns whether there was such a reader.
    pub fn remove_reader(&mut self, reader: ReaderId) -> Result<bool> {
        if reader == LOCAL_READER {
            return Err(crate::Error::InvalidName("this computer's own reader can't be removed".into()));
        }
        let tx = self.conn.transaction()?;
        // Their sittings go with their books.
        tx.execute("DELETE FROM documents WHERE reader_id = ?1", [reader])?;
        let removed = tx.execute("DELETE FROM readers WHERE id = ?1", [reader])?;
        tx.commit()?;
        Ok(removed > 0)
    }

    /// Add what one of `reader`'s devices recorded. A session the device
    /// names itself replaces the one stored under that name; for the rest,
    /// sessions already stored for the same book from the same kind of
    /// reading software that overlap an incoming one give way to it.
    /// Everything else stays.
    pub fn import(
        &mut self,
        reader: ReaderId,
        source: Source,
        device: Option<&str>,
        books: &[(Document, Vec<NewSession>)],
    ) -> Result<LogImport> {
        let mut report = LogImport::default();
        let tx = self.conn.transaction()?;
        for (document, sessions) in books {
            if sessions.is_empty() {
                continue;
            }
            report.books += 1;
            report.sessions += sessions.len();
            let id = document_id(&tx, reader, document)?;
            for s in sessions {
                // Kobalt reads inside Kobo's software, which records a
                // sitting of its own for the same reading: Kobalt's, which
                // leaves out its menus and sleep, is the one kept.
                let (mut start_progress, mut end_progress, mut pages) = (s.start_progress, s.end_progress, s.pages);
                match source {
                    Source::Kobalt => {
                        // What Kobo's sittings knew of how far the book was
                        // (see `mark`) goes to Kobalt's, which doesn't say.
                        let mut theirs = tx.prepare_cached(
                            "SELECT start_progress, end_progress, pages FROM sessions
                             WHERE source = 'kobo' AND started <= ?2 AND ended >= ?1
                               AND document_id IN (SELECT id FROM documents WHERE reader_id = ?3)
                             ORDER BY started",
                        )?;
                        let theirs = theirs
                            .query_map(params![s.started, s.ended, reader], |r| {
                                Ok((r.get::<_, Option<f64>>(0)?, r.get::<_, Option<f64>>(1)?, r.get::<_, u32>(2)?))
                            })?
                            .collect::<rusqlite::Result<Vec<_>>>()?;
                        start_progress = start_progress.or_else(|| theirs.iter().find_map(|t| t.0));
                        end_progress = end_progress.or_else(|| theirs.iter().rev().find_map(|t| t.1));
                        if pages == 0 {
                            pages = theirs.iter().map(|t| t.2).sum();
                        }
                        tx.execute(
                            "DELETE FROM sessions WHERE source = 'kobo' AND started <= ?2 AND ended >= ?1
                               AND document_id IN (SELECT id FROM documents WHERE reader_id = ?3)",
                            params![s.started, s.ended, reader],
                        )?;
                    }
                    Source::Kobo => {
                        let kobalts: bool = tx.query_row(
                            "SELECT EXISTS (SELECT 1 FROM sessions
                             WHERE source = 'kobalt' AND started <= ?2 AND ended >= ?1
                               AND document_id IN (SELECT id FROM documents WHERE reader_id = ?3))",
                            params![s.started, s.ended, reader],
                            |r| r.get(0),
                        )?;
                        if kobalts {
                            continue;
                        }
                    }
                    Source::KoReader => {}
                }
                if let Some(external) = &s.id {
                    // It stays with the book it was first filed under: the
                    // reader may name that book less well next time (its file
                    // gone from the device, say).
                    // A reader that says less this time (Kobo forgets where
                    // a sitting ended once it has reported it) leaves what
                    // was known. And with whoever it was first filed for:
                    // a device's own name for a sitting is one sitting.
                    let updated = tx.execute(
                        "UPDATE sessions SET device = ?3, started = ?4, ended = ?5, active_secs = ?6,
                           pages = CASE WHEN ?7 > 0 THEN ?7 ELSE pages END,
                           start_progress = coalesce(?8, start_progress), end_progress = coalesce(?9, end_progress)
                         WHERE source = ?1 AND external_id = ?2",
                        params![
                            source.as_str(),
                            external,
                            device,
                            s.started,
                            s.ended,
                            s.active_secs,
                            pages,
                            start_progress,
                            end_progress
                        ],
                    )?;
                    if updated > 0 {
                        continue;
                    }
                } else {
                    // The same sitting as last time (or that one grown) isn't new.
                    let overlapping = tx.execute(
                        "DELETE FROM sessions WHERE document_id = ?1 AND source = ?2 AND external_id IS NULL
                           AND started <= ?4 AND ended >= ?3",
                        params![id, source.as_str(), s.started, s.ended],
                    )?;
                    report.added += usize::from(overlapping == 0);
                }
                report.added += usize::from(s.id.is_some());
                tx.execute(
                    "INSERT INTO sessions (document_id, source, external_id, device, started, ended, active_secs,
                       pages, start_progress, end_progress)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        id,
                        source.as_str(),
                        s.id,
                        device,
                        s.started,
                        s.ended,
                        s.active_secs,
                        pages,
                        start_progress,
                        end_progress
                    ],
                )?;
            }
        }
        tx.commit()?;
        Ok(report)
    }

    /// Note where `reader`'s books were when they were closed, on the
    /// sittings those moments belong to: for reading software whose sessions
    /// don't say (Kobo's and Kobalt inside it, see [`kobo::marks`]). A
    /// sitting ends where its last mark was and starts where the book's mark
    /// before it was. Returns how many sittings were told something.
    pub fn mark(&mut self, reader: ReaderId, marks: &[Mark]) -> Result<usize> {
        /// A mark is its sitting's when it's this close to it (seconds):
        /// the two are written a moment apart.
        const NEAR: i64 = 120;
        #[derive(Default)]
        struct Told {
            start: Option<f64>,
            end: f64,
            pages: u32,
        }
        let mut sorted: Vec<&Mark> = marks.iter().filter(|m| (0.0..=1.0).contains(&m.progress)).collect();
        sorted.sort_by_key(|m| m.at);
        let tx = self.conn.transaction()?;
        let mut told: BTreeMap<i64, Told> = BTreeMap::new();
        let mut before: HashMap<String, f64> = HashMap::new();
        for m in sorted {
            let title = m.title.trim().to_lowercase();
            let sitting: Option<i64> = tx
                .query_row(
                    "SELECT s.id FROM sessions s JOIN documents d ON d.id = s.document_id
                     WHERE d.reader_id = ?4 AND lower(trim(d.title)) = ?1 AND s.source IN ('kobo', 'kobalt')
                       AND s.started - ?3 <= ?2 AND s.ended + ?3 >= ?2
                     ORDER BY abs(s.ended - ?2) LIMIT 1",
                    params![title, m.at, NEAR, reader],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(id) = sitting {
                let t = told.entry(id).or_default();
                t.start = t.start.or(before.get(&title).copied());
                t.end = m.progress;
                t.pages += m.pages;
            }
            before.insert(title, m.progress);
        }
        for (id, t) in &told {
            // The marks may be only the later part of what was there at an
            // earlier import: an earlier start and more pages stand.
            tx.execute(
                "UPDATE sessions SET end_progress = ?3, pages = max(pages, ?4),
                   start_progress = CASE WHEN ?2 IS NULL THEN start_progress
                                         WHEN start_progress IS NULL OR start_progress > ?2 THEN ?2
                                         ELSE start_progress END
                 WHERE id = ?1",
                params![id, t.start, t.end, t.pages],
            )?;
        }
        tx.commit()?;
        Ok(told.len())
    }

    /// Note where `reader`'s books stand, for reading software that keeps
    /// that apart from the reading itself (KOReader, see [`sidecar`]). Only
    /// books the log already has reading for are told: by fingerprint, or
    /// for a note without one, by title where one book of theirs has it.
    /// Returns how many books were told something new.
    pub fn note(&mut self, reader: ReaderId, standings: &[Standing]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut told = 0;
        for s in standings {
            let (by, name) = match s.fingerprint.as_deref().filter(|f| !f.is_empty()) {
                Some(fingerprint) => ("fingerprint = ?2", fingerprint),
                None => ("lower(trim(title)) = lower(trim(?2)) AND trim(?2) != ''", s.title.as_str()),
            };
            let mut found = tx
                .prepare_cached(&format!("SELECT id FROM documents WHERE reader_id = ?1 AND {by}"))?
                .query_map(params![reader, name], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            // A title two of their books share names neither.
            let (Some(id), None) = (found.pop(), found.pop()) else { continue };
            told += tx.execute(
                "UPDATE documents SET status = ?2, finished = coalesce(?3, finished)
                 WHERE id = ?1 AND (status IS NOT ?2 OR (?3 IS NOT NULL AND finished IS NOT ?3))",
                params![id, s.status.as_str(), s.finished.filter(|_| s.status == ReadStatus::Finished)],
            )?;
        }
        tx.commit()?;
        Ok(told)
    }

    /// Every book the log has reading for by `reader`.
    pub fn documents(&self, reader: ReaderId) -> Result<Vec<StoredDocument>> {
        // A finished book whose reader didn't say when, or says a time long
        // after it was last read, was finished when it was last read, as far
        // as the log can tell.
        let mut stmt = self.conn.prepare(
            "SELECT id, fingerprint, title, authors, percent, left_secs, status,
                    CASE WHEN status = 'finished' AND (finished IS NULL OR finished - ?2 >
                              (SELECT max(ended) FROM sessions WHERE document_id = documents.id))
                         THEN coalesce((SELECT max(ended) FROM sessions WHERE document_id = documents.id), finished)
                         ELSE finished END,
                    said_finished,
                    (SELECT coalesce(sum(active_secs), 0) FROM sessions
                     WHERE document_id = documents.id AND started > said_finished),
                    (SELECT end_progress FROM sessions
                     WHERE document_id = documents.id AND end_progress IS NOT NULL
                     ORDER BY ended DESC LIMIT 1)
             FROM documents WHERE reader_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![reader, MARKED_LATER], |r| {
            let fingerprint: String = r.get(1)?;
            let authors: String = r.get(3)?;
            let percent: Option<u8> = r.get(4)?;
            // One a newer Magnitide wrote is left out, not guessed at.
            let theirs = (r.get::<_, Option<String>>(6)?.as_deref().and_then(ReadStatus::parse), r.get(7)?);
            let said_finished: Option<i64> = r.get(8)?;
            // How far it is: as its reader says, or else where its last sitting ended.
            let last_ended_at: Option<f64> = r.get(10)?;
            let through = percent.or(last_ended_at.map(|p| (p.clamp(0.0, 1.0) * 100.0).round() as u8));
            let (status, finished) = standing(theirs, through, said_finished, r.get(9)?);
            Ok(StoredDocument {
                id: r.get(0)?,
                document: Document {
                    fingerprint: Some(fingerprint).filter(|f| !f.is_empty()),
                    title: r.get(2)?,
                    authors: authors.lines().map(str::to_owned).collect(),
                    percent,
                    left_secs: r.get(5)?,
                    status,
                    finished,
                },
                said_finished,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Take the word of whoever read a book that they finished it at `at`
    /// (seconds since the epoch), whatever its reading software says; or,
    /// with no time, take that back. Returns whether there is such a book.
    pub fn say_finished(&mut self, document: i64, at: Option<i64>) -> Result<bool> {
        Ok(self.conn.execute("UPDATE documents SET said_finished = ?2 WHERE id = ?1", params![document, at])? > 0)
    }

    /// Every session of `reader`'s, oldest first.
    pub fn sessions(&self, reader: ReaderId) -> Result<Vec<Session>> {
        let mut stmt = self.conn.prepare(
            "SELECT s.document_id, s.source, s.device, s.started, s.ended, s.active_secs, s.pages,
                    s.start_progress, s.end_progress
             FROM sessions s JOIN documents d ON d.id = s.document_id
             WHERE d.reader_id = ?1 ORDER BY s.started, s.id",
        )?;
        let rows = stmt.query_map([reader], |r| {
            let source: String = r.get(1)?;
            Ok((
                source,
                Session {
                    document: r.get(0)?,
                    source: Source::KoReader,
                    device: r.get(2)?,
                    started: r.get(3)?,
                    ended: r.get(4)?,
                    active_secs: r.get(5)?,
                    pages: r.get(6)?,
                    start_progress: r.get(7)?,
                    end_progress: r.get(8)?,
                },
            ))
        })?;
        let mut sessions = Vec::new();
        for row in rows {
            let (source, session) = row?;
            // A source a newer Magnitide wrote is left out, not guessed at.
            if let Some(source) = Source::parse(&source) {
                sessions.push(Session { source, ..session });
            }
        }
        Ok(sessions)
    }
}

/// A private copy of a reader's database, to read in place of the one on
/// the device: nothing there is opened or changed, and nothing the reader
/// is doing is in the way. With the journal beside it, if there is one, so
/// what was committed last is in the copy too. Removed when dropped.
pub(crate) struct Snapshot {
    dir: PathBuf,
    pub(crate) file: PathBuf,
}

impl Snapshot {
    pub(crate) fn of(path: &Path) -> Result<Self> {
        let dir = std::env::temp_dir().join(format!("magnitide-reading-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir)?;
        let snapshot = Self { file: dir.join("reader.sqlite"), dir };
        std::fs::copy(path, &snapshot.file)?;
        for journal in ["-wal", "-journal"] {
            let mut beside = path.as_os_str().to_owned();
            beside.push(journal);
            if Path::new(&beside).is_file() {
                std::fs::copy(&beside, snapshot.dir.join(format!("reader.sqlite{journal}")))?;
            }
        }
        Ok(snapshot)
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The file a Kobo's software names by where it is on the device itself
/// ("file:///mnt/onboard/Author/Book.epub", or the path alone, as Kobalt
/// has come to note a sitting's book), on the device mounted at `root`.
pub(crate) fn on_device(root: &Path, url: &str) -> Option<PathBuf> {
    let rel = url.strip_prefix("file://").unwrap_or(url).strip_prefix("/mnt/onboard/")?;
    // Nothing outside the device, whatever the database says.
    if rel.split('/').any(|part| part == "..") {
        return None;
    }
    let path = rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part));
    path.is_file().then_some(path)
}

/// The columns `table` has in `conn`'s database (none if it isn't there).
pub(crate) fn columns(conn: &Connection, table: &str) -> Result<std::collections::HashSet<String>> {
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info(?1)")?;
    Ok(stmt.query_map([table], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// The stored book of `reader`'s that `document` is, adding it if it's new.
/// A fingerprint names it where there is one (and brings its title up to
/// date); without, its title and authors do.
fn document_id(tx: &rusqlite::Transaction<'_>, reader: ReaderId, document: &Document) -> Result<i64> {
    let authors = document.authors.join("\n");
    let fingerprint = document.fingerprint.as_deref().unwrap_or("");
    let status = document.status.map(ReadStatus::as_str);
    let found: Option<i64> = if fingerprint.is_empty() {
        tx.query_row(
            "SELECT id FROM documents WHERE reader_id = ?3 AND fingerprint = '' AND title = ?1 AND authors = ?2",
            params![document.title, authors, reader],
            |r| r.get(0),
        )
        .optional()?
    } else {
        tx.query_row(
            "SELECT id FROM documents WHERE reader_id = ?2 AND fingerprint = ?1",
            params![fingerprint, reader],
            |r| r.get(0),
        )
        .optional()?
    };
    if let Some(id) = found {
        // A reader that doesn't say how far it is leaves what another said.
        // One that does says how long is left too, or that it doesn't know:
        // a figure from before would be for where the book was then.
        // Where it stands and when it was finished are kept likewise: a
        // book being read again was still finished when it was.
        tx.execute(
            "UPDATE documents SET title = ?1, authors = ?2, percent = coalesce(?4, percent),
               left_secs = CASE WHEN ?4 IS NULL THEN left_secs ELSE ?5 END,
               status = coalesce(?6, status), finished = coalesce(?7, finished)
             WHERE id = ?3",
            params![document.title, authors, id, document.percent, document.left_secs, status, document.finished],
        )?;
        return Ok(id);
    }
    tx.execute(
        "INSERT INTO documents (fingerprint, title, authors, percent, left_secs, reader_id, status, finished)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            fingerprint,
            document.title,
            authors,
            document.percent,
            document.left_secs,
            reader,
            status,
            document.finished
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

/// The library book each document is, if any (same order as `documents`).
/// By fingerprint first (`fingerprints`: the library's own, see
/// [`crate::Library::fingerprints`]); else by title, when one book has it
/// and its authors agree.
pub fn match_books(
    documents: &[StoredDocument],
    fingerprints: &HashMap<String, BookId>,
    catalog: &Catalog,
) -> Vec<Option<BookId>> {
    let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, b) in catalog.books.iter().enumerate() {
        by_title.entry(normalize_title(&b.title)).or_default().push(i);
    }
    documents
        .iter()
        .map(|d| {
            let d = &d.document;
            if let Some(book) = d.fingerprint.as_ref().and_then(|f| fingerprints.get(f)) {
                return Some(*book);
            }
            let title = normalize_title(&d.title);
            if title.is_empty() {
                return None;
            }
            let candidates = by_title.get(&title)?;
            let found = if d.authors.is_empty() {
                (candidates.len() == 1).then(|| candidates[0])
            } else {
                candidates.iter().copied().find(|&i| author_similarity(&d.authors, &catalog.books[i].authors) >= 1.0)
            };
            found.map(|i| catalog.books[i].id)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(fingerprint: Option<&str>, title: &str, author: &str) -> Document {
        Document::named(fingerprint.map(str::to_owned), title.into(), vec![author.into()])
    }

    fn sitting(started: i64, ended: i64) -> NewSession {
        NewSession {
            id: None,
            started,
            ended,
            active_secs: ended - started,
            pages: 3,
            start_progress: Some(0.1),
            end_progress: Some(0.2),
        }
    }

    #[test]
    fn an_unset_clock_is_left_out() {
        // A tablet's first minutes, before its clock was set (August 2000), then October 2026.
        let (then, now) = (966_640_621, 1_792_857_308);
        let books = vec![
            (doc(None, "Quickstart Guide", ""), vec![sitting(then, then + 60)]),
            (
                doc(Some("abc"), "Invincible #1", "Robert Kirkman"),
                vec![sitting(then + 100, then + 140), sitting(now, now + 300)],
            ),
        ];
        let kept = without_unset_clock(books);
        assert!(kept[0].1.is_empty());
        assert_eq!(kept[1].1.iter().map(|s| s.started).collect::<Vec<_>>(), vec![now]);
        // A book left with nothing isn't logged at all.
        let mut log = ReadingLog::in_memory().unwrap();
        assert_eq!(
            log.import(LOCAL_READER, Source::KoReader, None, &kept).unwrap(),
            LogImport { books: 1, sessions: 1, added: 1 }
        );
        assert_eq!(log.documents(LOCAL_READER).unwrap().len(), 1);
    }

    #[test]
    fn importing_again_changes_nothing_and_a_longer_sitting_replaces_itself() {
        let mut log = ReadingLog::in_memory().unwrap();
        let dune = doc(Some("abc"), "Dune", "Frank Herbert");
        let first = vec![(dune.clone(), vec![sitting(1_000, 1_600), sitting(9_000, 9_300)])];
        let report = log.import(LOCAL_READER, Source::KoReader, Some("Kobo"), &first).unwrap();
        assert_eq!(report, LogImport { books: 1, sessions: 2, added: 2 });
        assert_eq!(log.import(LOCAL_READER, Source::KoReader, Some("Kobo"), &first).unwrap().added, 0);
        assert_eq!(log.sessions(LOCAL_READER).unwrap().len(), 2);

        // The last sitting went on, and there's a new one.
        let later = vec![(dune.clone(), vec![sitting(9_000, 9_900), sitting(20_000, 20_500)])];
        let report = log.import(LOCAL_READER, Source::KoReader, Some("Kobo"), &later).unwrap();
        assert_eq!(report, LogImport { books: 1, sessions: 2, added: 1 });
        // What the device no longer has (the first sitting) stays.
        let spans: Vec<(i64, i64)> = log.sessions(LOCAL_READER).unwrap().iter().map(|s| (s.started, s.ended)).collect();
        assert_eq!(spans, [(1_000, 1_600), (9_000, 9_900), (20_000, 20_500)]);
        assert_eq!(log.documents(LOCAL_READER).unwrap().len(), 1);
    }

    #[test]
    fn books_are_known_by_fingerprint_or_else_by_title_and_authors() {
        let mut log = ReadingLog::in_memory().unwrap();
        let books = vec![
            (doc(Some("abc"), "Dune", "Frank Herbert"), vec![sitting(0, 10)]),
            // The same file, retitled on the reader.
            (doc(Some("abc"), "Dune (Dune #1)", "Frank Herbert"), vec![sitting(100, 110)]),
            (doc(None, "Hyperion", "Dan Simmons"), vec![sitting(200, 210)]),
            (doc(None, "Hyperion", "Dan Simmons"), vec![sitting(300, 310)]),
            // Nothing read: not kept.
            (doc(Some("zzz"), "Unread", "Nobody"), vec![]),
        ];
        log.import(LOCAL_READER, Source::KoReader, None, &books).unwrap();
        let documents = log.documents(LOCAL_READER).unwrap();
        let titles: Vec<&str> = documents.iter().map(|d| d.document.title.as_str()).collect();
        assert_eq!(titles, ["Dune (Dune #1)", "Hyperion"]);
        assert_eq!(documents[1].document.fingerprint, None);
        let per_document: Vec<i64> = log.sessions(LOCAL_READER).unwrap().iter().map(|s| s.document).collect();
        assert_eq!(per_document, [documents[0].id, documents[0].id, documents[1].id, documents[1].id]);
    }

    #[test]
    fn how_far_a_reader_was_is_kept_until_another_says() {
        let mut log = ReadingLog::in_memory().unwrap();
        let dune = |percent, left_secs| Document { percent, left_secs, ..doc(Some("abc"), "Dune", "Frank Herbert") };
        let far = |log: &ReadingLog| {
            let d = &log.documents(LOCAL_READER).unwrap()[0].document;
            (d.percent, d.left_secs)
        };
        log.import(LOCAL_READER, Source::Kobo, None, &[(dune(Some(40), Some(7_200)), vec![sitting(1_000, 1_600)])])
            .unwrap();
        assert_eq!(far(&log), (Some(40), Some(7_200)));
        // KOReader's statistics don't say.
        log.import(LOCAL_READER, Source::KoReader, None, &[(dune(None, None), vec![sitting(5_000, 5_600)])]).unwrap();
        assert_eq!(far(&log), (Some(40), Some(7_200)));
        // Further on, with no word on what's left: the old figure doesn't stand.
        log.import(LOCAL_READER, Source::Kobalt, None, &[(dune(Some(55), None), vec![sitting(9_000, 9_600)])]).unwrap();
        assert_eq!(far(&log), (Some(55), None));
    }

    #[test]
    fn a_log_from_before_percents_gains_them() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("log.sqlite");
        drop(ReadingLog::open(&path).unwrap());
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "ALTER TABLE documents DROP COLUMN percent; ALTER TABLE documents DROP COLUMN left_secs;
             ALTER TABLE documents DROP COLUMN status; ALTER TABLE documents DROP COLUMN finished;
             ALTER TABLE documents DROP COLUMN said_finished;
             DROP INDEX documents_reader; ALTER TABLE documents DROP COLUMN reader_id; DROP TABLE readers;
             DROP TABLE highlights;
             CREATE INDEX documents_fingerprint ON documents (fingerprint);
             PRAGMA user_version = 1;",
        )
        .unwrap();
        // Dune, read in 2026 and (its reader's clock unset) in 2000; a guide read only then.
        conn.execute_batch(
            "INSERT INTO documents (id, fingerprint, title, authors) VALUES (1, 'abc', 'Dune', ''), (2, '', 'Guide', '');
             INSERT INTO sessions (document_id, source, started, ended, active_secs, pages) VALUES
               (1, 'koreader', 1792857308, 1792857608, 300, 3),
               (1, 'koreader', 966640721, 966640761, 40, 1),
               (2, 'koreader', 966640621, 966640681, 60, 6);",
        )
        .unwrap();
        drop(conn);
        let log = ReadingLog::open(&path).unwrap();
        let documents = log.documents(LOCAL_READER).unwrap();
        assert_eq!(documents.len(), 1, "a book read only by an unset clock goes");
        let dune = &documents[0].document;
        assert_eq!((dune.title.as_str(), dune.percent, dune.left_secs), ("Dune", None, None));
        assert_eq!((dune.status, dune.finished), (None, None));
        // And so do sessions that clock timed.
        assert_eq!(
            log.sessions(LOCAL_READER).unwrap().iter().map(|s| s.started).collect::<Vec<_>>(),
            vec![1_792_857_308]
        );
        // What was there is the local reader's, the only one there is.
        assert_eq!(log.readers().unwrap(), [Reader { id: LOCAL_READER, name: "local".into() }]);
    }

    #[test]
    fn each_readers_reading_is_their_own() {
        let mut log = ReadingLog::in_memory().unwrap();
        let sam = log.add_reader(" Sam ").unwrap();
        assert_eq!(sam.name, "Sam");
        assert_eq!(log.reader_named("sam").unwrap(), Some(sam.clone()));
        assert_eq!(log.reader_named("nobody").unwrap(), None);
        let names: Vec<String> = log.readers().unwrap().into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["local", "Sam"]);

        // The same file, read by both: a book each, with how far each is.
        let dune = |percent| Document { percent, ..doc(Some("abc"), "Dune", "Frank Herbert") };
        log.import(LOCAL_READER, Source::Kobo, None, &[(dune(Some(40)), vec![sitting(1_000, 1_600)])]).unwrap();
        let theirs = [(dune(Some(90)), vec![sitting(1_200, 1_500), sitting(9_000, 9_300)])];
        assert_eq!(log.import(sam.id, Source::Kobo, None, &theirs).unwrap().added, 2);
        let far = |log: &ReadingLog, reader| log.documents(reader).unwrap()[0].document.percent;
        assert_eq!((far(&log, LOCAL_READER), far(&log, sam.id)), (Some(40), Some(90)));
        let spans = |log: &ReadingLog, reader| -> Vec<(i64, i64)> {
            log.sessions(reader).unwrap().iter().map(|s| (s.started, s.ended)).collect()
        };
        assert_eq!(spans(&log, LOCAL_READER), [(1_000, 1_600)]);
        assert_eq!(spans(&log, sam.id), [(1_200, 1_500), (9_000, 9_300)]);

        // Kobalt's sitting replaces Kobo's for whoever read it, not for
        // someone else reading at the same time.
        let kobalts = NewSession { id: Some("{a}".into()), ..sitting(1_190, 1_510) };
        log.import(sam.id, Source::Kobalt, None, &[(dune(None), vec![kobalts])]).unwrap();
        assert_eq!(spans(&log, LOCAL_READER), [(1_000, 1_600)]);
        assert_eq!(spans(&log, sam.id), [(1_190, 1_510), (9_000, 9_300)]);

        // A mark is for its reader's sitting.
        let mark = Mark { title: "Dune".into(), at: 1_050, progress: 0.5, pages: 4 };
        assert_eq!(log.mark(sam.id, std::slice::from_ref(&mark)).unwrap(), 0, "Sam had no sitting then");
        assert_eq!(log.mark(LOCAL_READER, &[mark]).unwrap(), 1);

        // Sam goes, with what was Sam's; the rest stays.
        assert!(log.remove_reader(sam.id).unwrap());
        assert!(!log.remove_reader(sam.id).unwrap());
        assert!(log.documents(sam.id).unwrap().is_empty() && log.sessions(sam.id).unwrap().is_empty());
        assert_eq!(spans(&log, LOCAL_READER), [(1_000, 1_600)]);
    }

    #[test]
    fn where_a_book_stands_is_kept_and_when_it_was_finished() {
        use ReadStatus::{Finished, Reading};
        let mut log = ReadingLog::in_memory().unwrap();
        let dune = |status, finished| Document { status, finished, ..doc(Some("abc"), "Dune", "Frank Herbert") };
        let stands = |log: &ReadingLog| {
            let d = &log.documents(LOCAL_READER).unwrap()[0].document;
            (d.status, d.finished)
        };

        // Finished, by a reader that doesn't say when: when it was last read.
        let sittings = vec![sitting(1_000, 1_600), sitting(5_000, 5_400)];
        log.import(LOCAL_READER, Source::Kobo, None, &[(dune(Some(Finished), None), sittings)]).unwrap();
        assert_eq!(stands(&log), (Some(Finished), Some(5_400)));
        // By one that does.
        log.import(
            LOCAL_READER,
            Source::Kobo,
            None,
            &[(dune(Some(Finished), Some(5_000)), vec![sitting(1_000, 1_600)])],
        )
        .unwrap();
        assert_eq!(stands(&log), (Some(Finished), Some(5_000)));
        // A reader that says nothing of it leaves what was known.
        log.import(LOCAL_READER, Source::KoReader, None, &[(dune(None, None), vec![sitting(7_000, 7_600)])]).unwrap();
        assert_eq!(stands(&log), (Some(Finished), Some(5_000)));
        // Being read again, it was still finished when it was.
        log.import(LOCAL_READER, Source::Kobo, None, &[(dune(Some(Reading), None), vec![sitting(9_000, 9_600)])])
            .unwrap();
        assert_eq!(stands(&log), (Some(Reading), Some(5_000)));
        // And finished again.
        log.import(
            LOCAL_READER,
            Source::Kobo,
            None,
            &[(dune(Some(Finished), Some(9_900)), vec![sitting(9_000, 9_600)])],
        )
        .unwrap();
        assert_eq!(stands(&log), (Some(Finished), Some(9_900)));
    }

    #[test]
    fn a_book_marked_finished_long_after_it_was_read_was_finished_when_it_was_last_read() {
        use ReadStatus::{Finished, Reading};
        let mut log = ReadingLog::in_memory().unwrap();
        let dune = |status, finished| Document { status, finished, ..doc(Some("abc"), "Dune", "Frank Herbert") };
        let read = |log: &mut ReadingLog, document, sittings: Vec<NewSession>| {
            log.import(LOCAL_READER, Source::Kobo, None, &[(document, sittings)]).unwrap();
        };
        let stands = |log: &ReadingLog| {
            let d = &log.documents(LOCAL_READER).unwrap()[0].document;
            (d.status, d.finished)
        };
        let day = 86_400;

        // Its last pages the next day, in a sitting too short to be logged: as its reader says.
        read(&mut log, dune(Some(Finished), Some(1_600 + day)), vec![sitting(1_000, 1_600)]);
        assert_eq!(stands(&log), (Some(Finished), Some(1_600 + day)));
        // Marked finished weeks after it was last read: finished then, not when it was marked.
        read(&mut log, dune(Some(Finished), Some(1_600 + 30 * day)), vec![sitting(1_000, 1_600)]);
        assert_eq!(stands(&log), (Some(Finished), Some(1_600)));
        // What its reader said is kept: read up to that time after all, it's as its reader says.
        read(&mut log, dune(Some(Finished), None), vec![sitting(29 * day, 29 * day + 600)]);
        assert_eq!(stands(&log), (Some(Finished), Some(1_600 + 30 * day)));
        // Being read again, when it was finished is left as it is.
        read(&mut log, dune(Some(Reading), None), vec![sitting(1_000, 1_600)]);
        assert_eq!(stands(&log), (Some(Reading), Some(1_600 + 30 * day)));
    }

    #[test]
    fn your_word_that_a_book_is_finished_stands_over_its_readers() {
        use ReadStatus::{Finished, Reading};
        let mut log = ReadingLog::in_memory().unwrap();
        let dune = |percent, status, finished| Document {
            percent,
            status,
            finished,
            ..doc(Some("abc"), "Dune", "Frank Herbert")
        };
        let read = |log: &mut ReadingLog, document, sittings: Vec<NewSession>| {
            log.import(LOCAL_READER, Source::Kobo, None, &[(document, sittings)]).unwrap();
        };
        let stands = |log: &ReadingLog| {
            let d = &log.documents(LOCAL_READER).unwrap()[0];
            (d.document.status, d.document.finished, d.said_finished)
        };

        // Left at 99%, before the pages after its end: its reader never hears it was finished.
        read(&mut log, dune(Some(99), Some(Reading), None), vec![sitting(1_000, 5_000)]);
        let id = log.documents(LOCAL_READER).unwrap()[0].id;
        assert_eq!(stands(&log), (Some(Reading), None, None));
        assert!(log.say_finished(id, Some(6_000)).unwrap());
        assert_eq!(stands(&log), (Some(Finished), Some(6_000), Some(6_000)));
        // The reader still says otherwise at the next import, and is opened for a look.
        read(&mut log, dune(Some(99), Some(Reading), None), vec![sitting(1_000, 5_000), sitting(7_000, 7_100)]);
        assert_eq!(stands(&log), (Some(Finished), Some(6_000), Some(6_000)));
        // The preview at its end, read through: still not the book again.
        read(&mut log, dune(Some(100), Some(Reading), None), vec![sitting(8_000, 9_000)]);
        assert_eq!(stands(&log), (Some(Finished), Some(6_000), Some(6_000)));
        // Marked finished on the reader later, with nothing more read: it was finished when you said.
        let mut log2 = ReadingLog::in_memory().unwrap();
        read(&mut log2, dune(Some(99), Some(Reading), None), vec![sitting(1_000, 5_000)]);
        let id2 = log2.documents(LOCAL_READER).unwrap()[0].id;
        log2.say_finished(id2, Some(6_000)).unwrap();
        read(&mut log2, dune(Some(100), Some(Finished), Some(50_000)), vec![sitting(1_000, 5_000)]);
        assert_eq!(stands(&log2), (Some(Finished), Some(6_000), Some(6_000)));

        // Begun again: it's being read, and was last finished when you said.
        read(&mut log, dune(Some(12), Some(Reading), None), vec![sitting(20_000, 21_000)]);
        assert_eq!(stands(&log), (Some(Reading), Some(6_000), Some(6_000)));
        // And finished again, as its reader says.
        read(&mut log, dune(Some(100), Some(Finished), Some(30_000)), vec![sitting(25_000, 29_000)]);
        assert_eq!(stands(&log), (Some(Finished), Some(30_000), Some(6_000)));

        // Taken back, it's as its reader says; and there's no saying it of a book that isn't there.
        assert!(log2.say_finished(id2, None).unwrap());
        assert_eq!(stands(&log2), (Some(Finished), Some(50_000), None));
        assert!(!log2.say_finished(id2 + 100, Some(1)).unwrap());
    }

    #[test]
    fn a_note_of_where_books_stand_reaches_the_books_the_log_has() {
        use ReadStatus::{Finished, OnHold, Reading};
        let mut log = ReadingLog::in_memory().unwrap();
        let sam = log.add_reader("Sam").unwrap();
        let dune = doc(Some("abc"), "Dune", "Frank Herbert");
        let emma = doc(None, "Emma", "Jane Austen");
        log.import(
            LOCAL_READER,
            Source::KoReader,
            None,
            &[(dune.clone(), vec![sitting(1_000, 1_600)]), (emma, vec![sitting(2_000, 2_600)])],
        )
        .unwrap();
        log.import(sam.id, Source::KoReader, None, &[(dune, vec![sitting(3_000, 3_600)])]).unwrap();
        let standing = |fingerprint: Option<&str>, title: &str, status, finished| Standing {
            fingerprint: fingerprint.map(str::to_owned),
            title: title.into(),
            status,
            finished,
        };
        let stands = |log: &ReadingLog, reader| -> Vec<(String, Option<ReadStatus>, Option<i64>)> {
            let documents = log.documents(reader).unwrap();
            documents.into_iter().map(|d| (d.document.title, d.document.status, d.document.finished)).collect()
        };

        let notes = [
            // By its fingerprint, whatever it's called there.
            standing(Some("abc"), "Dune (Unabridged)", Finished, Some(9_000)),
            // By its title, for want of one; and only a finished book has a day it was.
            standing(None, " emma ", OnHold, Some(9_500)),
            // Not a book the log has.
            standing(Some("zzz"), "Hyperion", Finished, Some(9_700)),
        ];
        assert_eq!(log.note(LOCAL_READER, &notes).unwrap(), 2);
        assert_eq!(
            stands(&log, LOCAL_READER),
            [("Dune".to_owned(), Some(Finished), Some(9_000)), ("Emma".to_owned(), Some(OnHold), None)]
        );
        // Yours, not anyone else's reading of the same book.
        assert_eq!(stands(&log, sam.id), [("Dune".to_owned(), None, None)]);
        // The same again tells nothing new.
        assert_eq!(log.note(LOCAL_READER, &notes).unwrap(), 0);

        // Picked up again, it was still finished when it was.
        assert_eq!(log.note(LOCAL_READER, &[standing(Some("abc"), "Dune", Reading, None)]).unwrap(), 1);
        assert_eq!(stands(&log, LOCAL_READER)[0], ("Dune".to_owned(), Some(Reading), Some(9_000)));

        // A title two books share names neither.
        log.import(
            LOCAL_READER,
            Source::KoReader,
            None,
            &[(doc(None, "Emma", "Somebody Else"), vec![sitting(4_000, 4_600)])],
        )
        .unwrap();
        assert_eq!(log.note(LOCAL_READER, &[standing(None, "Emma", Finished, Some(9_800))]).unwrap(), 0);
    }

    #[test]
    fn a_reader_needs_a_name_of_their_own() {
        let mut log = ReadingLog::in_memory().unwrap();
        log.add_reader("Sam").unwrap();
        for taken in ["", "  ", "sam", "SAM ", "Local"] {
            assert!(log.add_reader(taken).is_err(), "{taken:?}");
        }
        assert!(log.add_reader(&"x".repeat(MAX_READER_NAME + 1)).is_err());
        assert!(log.remove_reader(LOCAL_READER).is_err());
        assert_eq!(log.readers().unwrap().len(), 2);
    }

    #[test]
    fn a_newer_log_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("log.sqlite");
        drop(ReadingLog::open(&path).unwrap());
        Connection::open(&path).unwrap().pragma_update(None, "user_version", 99).unwrap();
        assert!(ReadingLog::open(&path).is_err());
    }

    #[test]
    fn documents_find_their_library_books() {
        use crate::Library;
        use crate::import::files::add_files;

        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("Dune - Frank Herbert.pdf"), "%PDF dune").unwrap();
        std::fs::write(src.join("Hyperion - Dan Simmons.pdf"), "%PDF hyperion").unwrap();
        let mut lib = Library::create(tmp.path().join("lib"), "Test").unwrap();
        add_files(&mut lib, &[src], |_| {}).unwrap();
        let catalog = lib.load_catalog().unwrap();
        let id = |title: &str| catalog.books.iter().find(|b| b.title == title).unwrap().id;
        let fingerprints = HashMap::from([("sent-copy".to_owned(), id("Hyperion"))]);

        let stored = |n: i64, d: Document| StoredDocument { id: n, document: d, said_finished: None };
        let documents = [
            // The fingerprint wins over a title that says otherwise.
            stored(1, doc(Some("sent-copy"), "Dune", "Frank Herbert")),
            stored(2, doc(Some("unknown"), "Dune", "Herbert, Frank")),
            stored(3, doc(None, "Dune", "Somebody Else")),
            stored(4, Document::named(None, "Hyperion".into(), vec![])),
            stored(5, doc(None, "Not Here", "Nobody")),
        ];
        assert_eq!(
            match_books(&documents, &fingerprints, &catalog),
            [Some(id("Hyperion")), Some(id("Dune")), None, Some(id("Hyperion")), None]
        );
    }
}
