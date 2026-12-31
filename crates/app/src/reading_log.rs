//! The reading log: when books were read and for how long, as the reading
//! software on e-readers recorded it (see `magnitide_core::readlog`). It's
//! the app's, in its own small database, beside the synced positions.
//!
//! A connected e-reader has what its reading software recorded read as it's
//! plugged in: a Kobo's own, and KOReader's or Kobalt's on whatever they're
//! installed on, with which books KOReader has as finished. The same files
//! from anywhere else (a tablet, a backup) can be imported by hand. Sessions are matched to the open library's books
//! each time the log is asked for, so they follow library switches.
//!
//! Reading is one reader's (see `readlog`): yours, unless it's from
//! someone Settings › Library Server lists as a reader of their own. What
//! such a reader's KOReader uploads goes to their log, and a file imported
//! by hand goes to whoever's the Reading page is showing. A device plugged
//! in is taken to be yours.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use magnitide_core::devices::Scan;
use magnitide_core::readlog::{
    self, LOCAL_READER, LogImport, ReadStatus, Reader, ReaderId, ReadingLog, Session, Source, highlights::Highlight,
    kobalt, kobo, koreader, sidecar,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use ts_rs::TS;

use crate::AppState;
use crate::commands::CmdResult;

/// The log changed. With it, whether it gained reading (true) or only what's
/// said of a book, as where it stands (false): the plugins waiting on the
/// log run for reading alone. Matches `onReadingLogChanged` in api.ts.
pub const READING_LOG_CHANGED_EVENT: &str = "reading-log-changed";

/// A book with reading in the log.
#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LoggedBook {
    /// Names it in `Session::document`.
    id: i64,
    /// The open library's book, when it's one of them.
    book_id: Option<i64>,
    /// As the reader had them.
    title: String,
    authors: Vec<String>,
    /// How far through it the reader last was (0–100), where it said.
    percent: Option<u8>,
    /// How long the reader itself reckons the rest will take (seconds).
    left_secs: Option<u32>,
    /// Where the reader says it stands, where it says.
    status: Option<ReadStatus>,
    /// When it was last finished (seconds since the epoch): as the reader
    /// says, or for a finished book it gives no time for, when it was last read.
    /// Both are as you said instead, where you have (`say_finished`).
    finished: Option<i64>,
    /// When you said you finished it, if you have.
    said_finished: Option<i64>,
}

/// The whole log, for the views to total as they like.
#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ReadingLogData {
    books: Vec<LoggedBook>,
    /// Oldest first.
    sessions: Vec<Session>,
}

/// The log's database: the app's, not any library's.
fn log_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map(|d| d.join("reading-log.sqlite")).map_err(|e| e.to_string())
}

/// The reader a library server user name's reading belongs to: one listed
/// under that name, or else you (any name is you until it's someone's).
/// Blocking.
pub fn reader_for(app: &AppHandle, user: &str) -> Reader {
    let local = || Reader { id: LOCAL_READER, name: "local".into() };
    let Ok(path) = log_path(app) else { return local() };
    // No log yet: no readers but you, and nothing worth making a log for.
    if !path.is_file() {
        return local();
    }
    match ReadingLog::open(&path).and_then(|log| log.reader_named(user)) {
        Ok(found) => found.unwrap_or_else(local),
        Err(e) => {
            eprintln!("reading log: whose reading {user:?} signs in for: {e}");
            local()
        }
    }
}

/// Read a device's own record of reading into `reader`'s log: Kobalt's
/// database, Kobo's, or else KOReader's statistics file. `device` is where
/// it came from, when that's a connected e-reader. Blocking.
fn import_file(app: &AppHandle, reader: ReaderId, file: &Path, device: Option<&Scan>) -> Result<LogImport, String> {
    let root = device.map(|s| s.device.root.as_path());
    let (source, books) = if kobalt::is_database(file) {
        (Source::Kobalt, kobalt::read(file, root))
    } else if kobo::is_database(file) {
        (Source::Kobo, kobo::read(file, root))
    } else {
        (Source::KoReader, koreader::read(file))
    };
    let books = readlog::without_unset_clock(books.map_err(|e| e.to_string())?);
    let mut log = ReadingLog::open(&log_path(app)?).map_err(|e| e.to_string())?;
    let name = device.map(|s| s.device.name.as_str());
    let report = log.import(reader, source, name, &books).map_err(|e| e.to_string())?;
    let mut highlights = 0;
    if source == Source::Kobo {
        // How far each book was when it was closed, for the sittings that
        // don't say (Kobalt's too: a device's are taken in before Kobo's).
        // Kobo keeps these only a while, and going without is no failure.
        if let Err(e) = kobo::marks(file).and_then(|marks| log.mark(reader, &marks)) {
            eprintln!("reading log: {e}");
        }
    }
    // The passages marked in its books are in the same database: Kobo's
    // keeps those of its own reader, Kobalt those of Kobalt.
    let marked = match source {
        Source::Kobo => Some(kobo::highlights(file, root)),
        Source::Kobalt => Some(kobalt::highlights(file, root)),
        _ => None,
    };
    if let Some(marked) = marked {
        match marked.and_then(|books| log.highlight(reader, source, name, &books)) {
            Ok(changed) => highlights = changed,
            Err(e) => eprintln!("reading log: highlights: {e}"),
        }
    }
    // A session that only went on isn't new, but its time is.
    if report.sessions > 0 {
        let _ = app.emit(READING_LOG_CHANGED_EVENT, true);
    } else if highlights > 0 {
        let _ = app.emit(READING_LOG_CHANGED_EVENT, false);
    }
    Ok(report)
}

/// A device was just connected: take in what its reading software recorded
/// (KOReader's, Kobalt's, Kobo's own: whichever are there), as yours: a
/// device says nothing of whose it is. Blocking (on the device watcher's
/// thread).
pub fn device_connected(app: &AppHandle, scan: &Scan) {
    let root = &scan.device.root;
    let files = [koreader::statistics_on(root), kobalt::database_on(root), kobo::database_on(root)];
    for file in files.into_iter().flatten() {
        if let Err(e) = import_file(app, LOCAL_READER, &file, Some(scan)) {
            eprintln!("reading {} on {}: {e}", file.display(), scan.device.name);
        }
    }
    // What KOReader keeps in a file beside each book, not in its statistics:
    // where the book stands (finished, and when), and the passages marked
    // in it. Where books stand is for the ones the log has by now, so
    // without highlights there's nothing to make a log for.
    let kept = sidecar::on_device(root);
    let standings: Vec<_> = kept.iter().filter_map(sidecar::Kept::standing).collect();
    let highlights: Vec<_> =
        kept.into_iter().filter(|k| !k.highlights.is_empty()).map(|k| (k.document, k.highlights)).collect();
    let Some(path) = log_path(app).ok().filter(|p| !highlights.is_empty() || (p.is_file() && !standings.is_empty()))
    else {
        return;
    };
    let told = ReadingLog::open(&path).and_then(|mut log| {
        let highlights = log.highlight(LOCAL_READER, Source::KoReader, Some(&scan.device.name), &highlights)?;
        Ok(highlights + log.note(LOCAL_READER, &standings)?)
    });
    match told {
        Ok(0) => {}
        Ok(_) => {
            let _ = app.emit(READING_LOG_CHANGED_EVENT, false);
        }
        Err(e) => eprintln!("reading what KOReader keeps of its books on {}: {e}", scan.device.name),
    }
}

/// Where the library server keeps the statistics KOReader uploads over Wi-Fi
/// (`magnitide_server::stats`): the app's, beside the log.
pub fn uploads_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("koreader-statistics"))
}

/// KOReader just uploaded its statistics to the library server, signed in
/// as `user`: take them in, as from a file picked by hand, for whoever
/// that is. Blocking (on the server's thread).
pub fn statistics_received(app: &AppHandle, user: &str, file: &Path) {
    if let Err(e) = import_file(app, reader_for(app, user).id, file, None) {
        eprintln!("reading the statistics KOReader sent ({}): {e}", file.display());
    }
}

/// The book of `lib`'s each of the log's `documents` is, if any (in their order).
fn library_books(
    documents: &[readlog::StoredDocument],
    lib: &crate::Loaded,
) -> magnitide_core::Result<Vec<Option<i64>>> {
    let fingerprints = match &lib.native {
        Some(native) => native.lock().unwrap_or_else(|e| e.into_inner()).fingerprints()?,
        None => HashMap::new(),
    };
    Ok(readlog::match_books(documents, &fingerprints, &lib.catalog))
}

/// The passages you marked in `lib`'s books and your notes on them, by the
/// book: what a search's `highlights:` goes by. Yours, as the library's
/// list is. Blocking.
pub fn marked(app: &AppHandle, lib: &crate::Loaded) -> Result<HashMap<i64, Vec<String>>, String> {
    let path = log_path(app)?;
    let mut marked: HashMap<i64, Vec<String>> = HashMap::new();
    if !path.is_file() {
        return Ok(marked);
    }
    let read = || -> magnitide_core::Result<_> {
        let log = ReadingLog::open(&path)?;
        let highlights = log.highlights(LOCAL_READER)?;
        if highlights.is_empty() {
            return Ok((highlights, HashMap::new()));
        }
        let documents = log.documents(LOCAL_READER)?;
        let books = library_books(&documents, lib)?;
        let books: HashMap<i64, i64> = documents.iter().zip(books).filter_map(|(d, b)| Some((d.id, b?))).collect();
        Ok((highlights, books))
    };
    let (highlights, books) = read().map_err(|e| e.to_string())?;
    for h in highlights {
        let Some(&book) = books.get(&h.document) else { continue };
        let of = marked.entry(book).or_default();
        of.extend([Some(h.text), h.note].into_iter().flatten().filter(|s| !s.trim().is_empty()));
    }
    // One with nothing to it is no highlight.
    marked.retain(|_, of| !of.is_empty());
    Ok(marked)
}

/// `reader`'s books in the log, matched to `lib`'s where there's one, and
/// their sessions.
fn read(path: &Path, reader: ReaderId, lib: Option<&crate::Loaded>) -> magnitide_core::Result<ReadingLogData> {
    if !path.is_file() {
        return Ok(ReadingLogData { books: Vec::new(), sessions: Vec::new() });
    }
    let log = ReadingLog::open(path)?;
    let documents = log.documents(reader)?;
    let matched = match lib {
        Some(lib) => library_books(&documents, lib)?,
        None => vec![None; documents.len()],
    };
    let books = documents
        .into_iter()
        .zip(matched)
        .map(|(d, book_id)| LoggedBook {
            id: d.id,
            book_id,
            title: d.document.title,
            authors: d.document.authors,
            percent: d.document.percent,
            left_secs: d.document.left_secs,
            status: d.document.status,
            finished: d.document.finished,
            said_finished: d.said_finished,
        })
        .collect();
    Ok(ReadingLogData { books, sessions: log.sessions(reader)? })
}

/// A reader's reading log (yours, unless `reader` says whose), its books
/// matched to the open library's.
#[tauri::command]
pub async fn reading_log(
    app: AppHandle,
    state: State<'_, AppState>,
    reader: Option<ReaderId>,
) -> CmdResult<ReadingLogData> {
    let path = log_path(&app)?;
    let lib = state.current();
    tauri::async_runtime::spawn_blocking(move || read(&path, reader.unwrap_or(LOCAL_READER), lib.as_deref()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// The passages marked in a reader's books (yours, unless `reader` says
/// whose), with what was written about them: book by book (`document` is a
/// `LoggedBook`'s id), each book's in the order they come in it.
#[tauri::command]
pub async fn highlights(app: AppHandle, reader: Option<ReaderId>) -> CmdResult<Vec<Highlight>> {
    let path = log_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        if !path.is_file() {
            return Ok(Vec::new());
        }
        ReadingLog::open(&path)?.highlights(reader.unwrap_or(LOCAL_READER))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e: magnitide_core::Error| e.to_string())
}

/// The reading log as a library action reads it (the `reading-log`
/// capability): your books matched to `lib`'s, and your sessions. Never
/// another reader's: a plugin signed in to your account elsewhere would
/// send their reading there as yours. Blocking.
pub fn load(
    app: &AppHandle,
    lib: Option<&crate::Loaded>,
) -> Result<(Vec<magnitide_plugins_wasm::LoggedBook>, Vec<Session>), String> {
    let data = read(&log_path(app)?, LOCAL_READER, lib).map_err(|e| e.to_string())?;
    let books = data
        .books
        .into_iter()
        .map(|b| magnitide_plugins_wasm::LoggedBook {
            document: b.id,
            book: b.book_id,
            title: b.title,
            authors: b.authors,
            percent: b.percent,
            left_secs: b.left_secs,
            status: b.status,
            finished: b.finished,
        })
        .collect();
    Ok((books, data.sessions))
}

/// Import a file picked by hand: KOReader's statistics (`statistics.sqlite3`),
/// Kobalt's database (`kobalt.sqlite`) or Kobo's (`KoboReader.sqlite`), as
/// yours unless `reader` says whose.
#[tauri::command]
pub async fn import_reading_statistics(app: AppHandle, path: String, reader: Option<ReaderId>) -> CmdResult<LogImport> {
    tauri::async_runtime::spawn_blocking(move || {
        import_file(&app, reader.unwrap_or(LOCAL_READER), Path::new(&path), None)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Take the word of whoever read a book in the log (`document`, a
/// `LoggedBook`'s id) that they finished it at `at` (seconds since the
/// epoch), whatever its e-reader says: one left just short of its end never
/// tells. With no time, take that back.
#[tauri::command]
pub async fn say_finished(app: AppHandle, document: i64, at: Option<i64>) -> CmdResult<()> {
    let path = log_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || ReadingLog::open(&path)?.say_finished(document, at))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e: magnitide_core::Error| e.to_string())?;
    let _ = app.emit(READING_LOG_CHANGED_EVENT, false);
    Ok(())
}

/// Everyone the log keeps reading for: you first, then the readers added
/// in Settings › Library Server.
#[tauri::command]
pub async fn readers(app: AppHandle) -> CmdResult<Vec<Reader>> {
    let path = log_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        if !path.is_file() {
            return Ok(vec![Reader { id: LOCAL_READER, name: "local".into() }]);
        }
        ReadingLog::open(&path)?.readers()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e: magnitide_core::Error| e.to_string())
}

/// Keep the reading of whoever signs in to the library server as `name`
/// apart from yours, from now on. Returns every reader.
#[tauri::command]
pub async fn add_reader(app: AppHandle, name: String) -> CmdResult<Vec<Reader>> {
    let path = log_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut log = ReadingLog::open(&path)?;
        log.add_reader(&name)?;
        log.readers()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e: magnitide_core::Error| match e {
        // Said as a sentence of its own, without "invalid name:" before it.
        magnitide_core::Error::InvalidName(why) => {
            let mut letters = why.chars();
            letters.next().map_or_else(String::new, |first| format!("{}{}.", first.to_uppercase(), letters.as_str()))
        }
        e => e.to_string(),
    })
}

/// Forget a reader and their reading log. What they sync from then on is
/// taken to be yours again. Returns the readers left.
#[tauri::command]
pub async fn remove_reader(app: AppHandle, reader: ReaderId) -> CmdResult<Vec<Reader>> {
    let path = log_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut log = ReadingLog::open(&path)?;
        log.remove_reader(reader)?;
        log.readers()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e: magnitide_core::Error| e.to_string())
}
