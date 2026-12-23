//! The reading log: when books were read and for how long, as the reading
//! software on e-readers recorded it (see `magnitide_core::readlog`). It's
//! the app's, in its own small database, beside the synced positions.
//!
//! A connected e-reader with KOReader on it has its statistics read as it's
//! plugged in; a statistics file from anywhere else (a tablet, a backup) can
//! be imported by hand. Sessions are matched to the open library's books
//! each time the log is asked for, so they follow library switches.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use magnitide_core::devices::Scan;
use magnitide_core::readlog::{self, LogImport, ReadingLog, Session, Source, koreader};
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

/// Read a KOReader statistics file into the log. Blocking.
fn import_koreader(app: &AppHandle, file: &Path, device: Option<&str>) -> Result<LogImport, String> {
    let books = koreader::read(file).map_err(|e| e.to_string())?;
    let mut log = ReadingLog::open(&log_path(app)?).map_err(|e| e.to_string())?;
    let report = log.import(Source::KoReader, device, &books).map_err(|e| e.to_string())?;
    if report.added > 0 {
        let _ = app.emit(READING_LOG_CHANGED_EVENT, ());
    }
    Ok(report)
}

/// A device was just connected: take in what its reading software recorded.
/// Blocking (on the device watcher's thread).
pub fn device_connected(app: &AppHandle, scan: &Scan) {
    let Some(file) = koreader::statistics_on(&scan.device.root) else { return };
    if let Err(e) = import_koreader(app, &file, Some(&scan.device.name)) {
        eprintln!("reading KOReader's statistics on {}: {e}", scan.device.name);
    }
}

/// The reading log, its books matched to the open library's.
#[tauri::command]
pub async fn reading_log(app: AppHandle, state: State<'_, AppState>) -> CmdResult<ReadingLogData> {
    let path = log_path(&app)?;
    let lib = state.current();
    tauri::async_runtime::spawn_blocking(move || {
        if !path.is_file() {
            return Ok(ReadingLogData { books: Vec::new(), sessions: Vec::new() });
        }
        let log = ReadingLog::open(&path)?;
        let documents = log.documents()?;
        let matched = match &lib {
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
            .map(|(d, book_id)| LoggedBook { id: d.id, book_id, title: d.document.title, authors: d.document.authors })
            .collect();
        Ok(ReadingLogData { books, sessions: log.sessions()? })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e: magnitide_core::Error| e.to_string())
}

/// Import a KOReader statistics file (`statistics.sqlite3`) picked by hand.
#[tauri::command]
pub async fn import_reading_statistics(app: AppHandle, path: String) -> CmdResult<LogImport> {
    tauri::async_runtime::spawn_blocking(move || import_koreader(&app, Path::new(&path), None))
        .await
        .map_err(|e| e.to_string())?
}
