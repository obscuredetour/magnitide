//! The reading log: when books were read and for how long, as the reading
//! software on e-readers recorded it (see `magnitide_core::readlog`). It's
//! the app's, in its own small database, beside the synced positions.
//!
//! A connected e-reader has what its reading software recorded read as it's
//! plugged in: a Kobo's own, and KOReader's or Kobalt's on whatever they're
//! installed on. The same files from anywhere else (a tablet, a backup) can
//! be imported by hand. Sessions are matched to the open library's books
//! each time the log is asked for, so they follow library switches.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use magnitide_core::devices::Scan;
use magnitide_core::readlog::{self, LogImport, ReadingLog, Session, Source, kobalt, kobo, koreader};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use ts_rs::TS;

use crate::AppState;
use crate::commands::CmdResult;

/// The log gained sessions. Matches `onReadingLogChanged` in api.ts.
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

/// Read a reader's own record of reading into the log: Kobalt's database,
/// Kobo's, or else KOReader's statistics file. `device` is where it came
/// from, when that's a connected e-reader. Blocking.
fn import_file(app: &AppHandle, file: &Path, device: Option<&Scan>) -> Result<LogImport, String> {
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
    let report = log.import(source, name, &books).map_err(|e| e.to_string())?;
    if source == Source::Kobo {
        // How far each book was when it was closed, for the sittings that
        // don't say (Kobalt's too: a device's are taken in before Kobo's).
        // Kobo keeps these only a while, and going without is no failure.
        if let Err(e) = kobo::marks(file).and_then(|marks| log.mark(&marks)) {
            eprintln!("reading log: {e}");
        }
    }
    // A session that only went on isn't new, but its time is.
    if report.sessions > 0 {
        let _ = app.emit(READING_LOG_CHANGED_EVENT, ());
    }
    Ok(report)
}

/// A device was just connected: take in what its reading software recorded
/// (KOReader's, Kobalt's, Kobo's own: whichever are there). Blocking (on the
/// device watcher's thread).
pub fn device_connected(app: &AppHandle, scan: &Scan) {
    let root = &scan.device.root;
    let files = [koreader::statistics_on(root), kobalt::database_on(root), kobo::database_on(root)];
    for file in files.into_iter().flatten() {
        if let Err(e) = import_file(app, &file, Some(scan)) {
            eprintln!("reading {} on {}: {e}", file.display(), scan.device.name);
        }
    }
}

/// Where the library server keeps the statistics KOReader uploads over Wi-Fi
/// (`magnitide_server::stats`): the app's, beside the log.
pub fn uploads_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("koreader-statistics"))
}

/// KOReader just uploaded its statistics to the library server: take them
/// in, as from a file picked by hand. Blocking (on the server's thread).
pub fn statistics_received(app: &AppHandle, file: &Path) {
    if let Err(e) = import_file(app, file, None) {
        eprintln!("reading the statistics KOReader sent ({}): {e}", file.display());
    }
}

/// The log's books, matched to `lib`'s where there's one, and its sessions.
fn read(path: &Path, lib: Option<&crate::Loaded>) -> magnitide_core::Result<ReadingLogData> {
    if !path.is_file() {
        return Ok(ReadingLogData { books: Vec::new(), sessions: Vec::new() });
    }
    let log = ReadingLog::open(path)?;
    let documents = log.documents()?;
    let matched = match lib {
        Some(lib) => {
            let fingerprints = match &lib.native {
                Some(native) => native.lock().unwrap_or_else(|e| e.into_inner()).fingerprints()?,
                None => HashMap::new(),
            };
            readlog::match_books(&documents, &fingerprints, &lib.catalog)
        }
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
        })
        .collect();
    Ok(ReadingLogData { books, sessions: log.sessions()? })
}

/// The reading log, its books matched to the open library's.
#[tauri::command]
pub async fn reading_log(app: AppHandle, state: State<'_, AppState>) -> CmdResult<ReadingLogData> {
    let path = log_path(&app)?;
    let lib = state.current();
    tauri::async_runtime::spawn_blocking(move || read(&path, lib.as_deref()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// The reading log as a library action reads it (the `reading-log`
/// capability): its books matched to `lib`'s, and its sessions. Blocking.
pub fn load(
    app: &AppHandle,
    lib: Option<&crate::Loaded>,
) -> Result<(Vec<magnitide_plugins_wasm::LoggedBook>, Vec<Session>), String> {
    let data = read(&log_path(app)?, lib).map_err(|e| e.to_string())?;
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
        })
        .collect();
    Ok((books, data.sessions))
}

/// Import a file picked by hand: KOReader's statistics (`statistics.sqlite3`),
/// Kobalt's database (`kobalt.sqlite`) or Kobo's (`KoboReader.sqlite`).
#[tauri::command]
pub async fn import_reading_statistics(app: AppHandle, path: String) -> CmdResult<LogImport> {
    tauri::async_runtime::spawn_blocking(move || import_file(&app, Path::new(&path), None))
        .await
        .map_err(|e| e.to_string())?
}
