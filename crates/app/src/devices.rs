//! Connected e-readers: a background watcher notices devices being mounted
//! and unmounted, scans them, and tells the UI (`devices-changed`). Which
//! library books are on a device is worked out on request, against whatever
//! library is open, so it follows library switches and edits. A Kindle that
//! connects gets back the cover thumbnails it lost for library books.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use magnitide_core::devices::{self, DeviceKind, MatchedBy, Scan};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use ts_rs::TS;

use crate::AppState;
use crate::commands::{CmdResult, write_library};

/// Event name matches `onDevicesChanged` in ui/src/api.ts.
pub const DEVICES_CHANGED_EVENT: &str = "devices-changed";

/// Sent while books are copied to a device. Matches `onTransferProgress` in ui/src/api.ts.
pub const TRANSFER_PROGRESS_EVENT: &str = "transfer-progress";

/// Where sending has got to: about to handle book `done + 1` of `total`.
#[derive(Clone, Serialize, TS)]
#[ts(export)]
pub struct TransferProgress {
    done: usize,
    total: usize,
    title: String,
    /// Converting the book to this format before copying it.
    converting: Option<String>,
}

/// How often the mounted volumes are checked (a directory listing; cheap).
const POLL: Duration = Duration::from_secs(3);

/// A connected device and which library books are on it.
#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    /// Its mount point; names it in commands.
    id: String,
    name: String,
    kind: DeviceKind,
    /// Formats it reads, best first.
    formats: Vec<String>,
    total_bytes: Option<u64>,
    free_bytes: Option<u64>,
    /// Book files on the device.
    files: usize,
    hits: Vec<DeviceHit>,
    /// Device files not matched to a library book ('/'-separated paths).
    unmatched: Vec<String>,
}

/// A library book found on a device.
#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DeviceHit {
    book_id: i64,
    /// Relative to the device root.
    path: String,
    format: String,
    matched_by: MatchedBy,
    /// The library's book lacks this format, so it can be copied from the device.
    new_format: bool,
}

/// Watch for devices for as long as the app runs.
pub fn watch(app: AppHandle) {
    std::thread::Builder::new()
        .name("device-watcher".into())
        .spawn(move || {
            let mut series_due = Vec::new();
            loop {
                update(&app, &mut series_due);
                std::thread::sleep(POLL);
            }
        })
        .expect("spawning the device watcher");
}

/// Rescan if the set of connected devices changed. `series_due`: Kobos whose
/// series haven't been written since they connected (no library was open yet).
fn update(app: &AppHandle, series_due: &mut Vec<PathBuf>) {
    let found = devices::connected();
    let state = app.state::<AppState>();
    series_due.retain(|root| found.iter().any(|d| d.root == *root));
    if state.current().is_some() {
        for root in series_due.drain(..) {
            write_series(app, &root);
        }
    }
    let current = state.devices();
    let unchanged = found.len() == current.len() && found.iter().all(|d| current.iter().any(|s| s.device == *d));
    if unchanged {
        return;
    }
    let mut fresh = Vec::new();
    let scans = found
        .into_iter()
        .map(|d| match current.iter().find(|s| s.device == d) {
            Some(s) => s.clone(),
            None => {
                let s = Arc::new(devices::scan(&d));
                fresh.push(s.clone());
                s
            }
        })
        .collect();
    state.set_devices(scans);
    let _ = app.emit(DEVICES_CHANGED_EVENT, ());
    // What the device's reading software recorded goes into the reading log.
    for scan in &fresh {
        crate::reading_log::device_connected(app, scan);
    }
    // Written on the next round, when the UI has had the device to show.
    series_due.extend(fresh.iter().filter(|s| s.device.kind == DeviceKind::Kobo).map(|s| s.device.root.clone()));
    // A Kindle that has been online may have deleted the covers of books it
    // didn't get from Amazon (calibre's workaround: put them back on connect).
    for scan in fresh.iter().filter(|s| s.device.kind == DeviceKind::Kindle) {
        if let Some(lib) = state.current() {
            let r = restore_covers(scan, &lib);
            for f in &r.failed {
                eprintln!("restoring a cover thumbnail on {}: {f}", scan.device.name);
            }
        }
    }
}

/// Write the cover thumbnails missing from a Kindle, for books from `lib` on it.
fn restore_covers(scan: &Scan, lib: &crate::Loaded) -> devices::kindle::ThumbnailReport {
    let matches = devices::match_books(scan, &lib.catalog, &lib.root);
    devices::kindle::restore_thumbnails(scan, &matches, &lib.catalog, &lib.root)
}

/// Put back the cover thumbnails missing from a Kindle (it deletes some once
/// online), for the open library's books on it.
#[tauri::command]
pub async fn restore_kindle_covers(
    state: State<'_, AppState>,
    id: String,
) -> CmdResult<devices::kindle::ThumbnailReport> {
    let scan = state.device(&id)?;
    if scan.device.kind != DeviceKind::Kindle {
        return Err("Only a Kindle keeps cover thumbnails.".into());
    }
    let lib = state.current().ok_or("No library is open")?;
    tauri::async_runtime::spawn_blocking(move || restore_covers(&scan, &lib)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_devices(state: State<'_, AppState>) -> CmdResult<Vec<DeviceInfo>> {
    let scans = state.devices();
    let lib = state.current();
    tauri::async_runtime::spawn_blocking(move || scans.iter().map(|s| info(s, lib.as_deref())).collect())
        .await
        .map_err(|e| e.to_string())
}

fn info(scan: &Scan, lib: Option<&crate::Loaded>) -> DeviceInfo {
    let matches = match lib {
        Some(lib) => devices::match_books(scan, &lib.catalog, &lib.root),
        None => vec![None; scan.files.len()],
    };
    let mut hits = Vec::new();
    let mut unmatched = Vec::new();
    for (f, m) in scan.files.iter().zip(matches) {
        match m {
            Some((book_id, matched_by)) => {
                let new_format = lib
                    .and_then(|l| l.catalog.get(book_id))
                    .is_some_and(|b| !b.formats.iter().any(|have| have.format == f.format));
                hits.push(DeviceHit { book_id, path: f.path.clone(), format: f.format.clone(), matched_by, new_format })
            }
            None => unmatched.push(f.path.clone()),
        }
    }
    DeviceInfo {
        id: scan.device.root.display().to_string(),
        name: scan.device.name.clone(),
        kind: scan.device.kind,
        formats: devices::transfer::readable(scan.device.kind).iter().map(|f| (*f).to_owned()).collect(),
        total_bytes: scan.space.map(|s| s.0),
        free_bytes: scan.space.map(|s| s.1),
        files: scan.files.len(),
        hits,
        unmatched,
    }
}

/// Scan a device again (after books were added or removed on it).
#[tauri::command]
pub async fn rescan_device(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let device = state.device(&id)?.device.clone();
    let scan = tauri::async_runtime::spawn_blocking(move || devices::scan(&device)).await.map_err(|e| e.to_string())?;
    let fresh = Arc::new(scan);
    let scans = state.devices().into_iter().map(|s| if s.device == fresh.device { fresh.clone() } else { s }).collect();
    state.set_devices(scans);
    let _ = app.emit(DEVICES_CHANGED_EVENT, ());
    Ok(())
}

/// Rescan one device after changing it, and tell the UI.
fn rescanned(app: &AppHandle, root: &Path) {
    let state = app.state::<AppState>();
    let scans = state
        .devices()
        .into_iter()
        .map(|s| if s.device.root == root { Arc::new(devices::scan(&s.device)) } else { s })
        .collect();
    state.set_devices(scans);
    let _ = app.emit(DEVICES_CHANGED_EVENT, ());
}

/// Copy books from the open library to a device (in the format it reads
/// best; EPUBs get the library's metadata written into the copy). Formats
/// converted on the way are added to a Magnitide library's books too.
#[tauri::command]
pub async fn send_to_device(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    book_ids: Vec<i64>,
    format: Option<String>,
) -> CmdResult<devices::transfer::SendReport> {
    let scan = state.device(&id)?;
    let lib = state.current().ok_or("No library is open")?;
    // Books already on the device aren't sent again.
    let already: std::collections::HashSet<i64> =
        devices::match_books(&scan, &lib.catalog, &lib.root).into_iter().flatten().map(|(b, _)| b).collect();
    let app2 = app.clone();
    let report = tauri::async_runtime::spawn_blocking(move || {
        let converter = magnitide_core::convert::Converter::detect();
        let books: Vec<&magnitide_catalog::Book> =
            book_ids.iter().filter(|b| !already.contains(b)).filter_map(|b| lib.catalog.get(*b)).collect();
        let free = devices::volumes::space(&scan.device.root).map(|s| s.1);
        let origin = devices::transfer::Origin { root: &lib.root, keep_in: lib.native.as_deref() };
        let report = devices::transfer::send(&scan.device, &books, origin, free, format.as_deref(), &converter, |p| {
            let progress = TransferProgress {
                done: p.done,
                total: p.total,
                title: p.title.to_owned(),
                converting: p.converting.map(str::to_owned),
            };
            let _ = app2.emit(TRANSFER_PROGRESS_EVENT, progress);
        });
        // Show the kept formats (before the rescan, which the UI matches against the library).
        if report.kept > 0
            && let Some(native) = &lib.native
        {
            match native.lock().unwrap_or_else(|e| e.into_inner()).load_catalog() {
                Ok(catalog) => app2.state::<AppState>().replace(lib.with_catalog(catalog)),
                Err(e) => eprintln!("reloading the library after sending: {e}"),
            }
        }
        rescanned(&app2, &scan.device.root);
        // New books go straight onto their shelves on a Kobo.
        let mut report = report;
        if report.sent > 0 {
            match sync_shelves(&app2, &scan.device.root) {
                Ok(c) => report.collections = c,
                Err(e) => report.warnings.push(format!("Shelves weren't written to the device: {e}")),
            }
            if let Err(e) = sync_series(&app2, &scan.device.root) {
                report.warnings.push(format!("Series weren't written to the device: {e}"));
            }
        }
        report
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(report)
}

/// Write the open library's shelves to a Kobo as collections (Kobo's own app
/// and KOReader), from its latest scan. None when there's nothing to do: not
/// a Kobo, a calibre library, or no shelves.
fn sync_shelves(app: &AppHandle, root: &Path) -> Result<Option<devices::collections::CollectionsReport>, String> {
    let state = app.state::<AppState>();
    let Some(scan) = state.devices().into_iter().find(|s| s.device.root == root) else { return Ok(None) };
    if scan.device.kind != DeviceKind::Kobo {
        return Ok(None);
    }
    let lib = state.current().ok_or("No library is open")?;
    let Some(native) = lib.native.clone() else { return Ok(None) };
    let shelf_books = native.lock().unwrap_or_else(|e| e.into_inner()).shelf_books().map_err(|e| e.to_string())?;
    if shelf_books.is_empty() {
        return Ok(None);
    }
    let matches = devices::match_books(&scan, &lib.catalog, &lib.root);
    let plan = devices::collections::Plan::new(&shelf_books, &scan, &matches);
    Ok(Some(devices::collections::sync_kobo(root, &plan, &backups_dir(app, &scan)?)))
}

/// Where a device's own files are copied before they're changed.
fn backups_dir(app: &AppHandle, scan: &Scan) -> Result<PathBuf, String> {
    let cache = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    Ok(cache.join("device-backups").join(magnitide_core::paths::sanitize(&scan.device.name, 64)))
}

/// Write the open library's series to a Kobo's database, for the books on it
/// (and, for ones just sent, for when it imports them).
fn sync_series(app: &AppHandle, root: &Path) -> Result<(), String> {
    let state = app.state::<AppState>();
    let Some(scan) = state.devices().into_iter().find(|s| s.device.root == root) else { return Ok(()) };
    if scan.device.kind != DeviceKind::Kobo {
        return Ok(());
    }
    let lib = state.current().ok_or("No library is open")?;
    let matches = devices::match_books(&scan, &lib.catalog, &lib.root);
    let plan = devices::series::Plan::new(&scan, &matches, &lib.catalog);
    devices::series::sync(root, &plan, &backups_dir(app, &scan)?).map(|_| ())
}

fn write_series(app: &AppHandle, root: &Path) {
    if let Err(e) = sync_series(app, root) {
        eprintln!("writing series to {}: {e}", root.display());
    }
}

/// Write the library's shelves to a connected Kobo now.
#[tauri::command]
pub async fn sync_device_shelves(app: AppHandle, id: String) -> CmdResult<devices::collections::CollectionsReport> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let scan = state.device(&id)?;
        if scan.device.kind != DeviceKind::Kobo {
            return Err("Shelves can only be written to a Kobo so far.".to_owned());
        }
        sync_shelves(&app, &scan.device.root)?.ok_or_else(|| "There are no shelves to write.".to_owned())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Delete books' files from a device (and KOReader's notes for them).
#[tauri::command]
pub async fn remove_from_device(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    book_ids: Vec<i64>,
) -> CmdResult<devices::transfer::RemoveReport> {
    let scan = state.device(&id)?;
    let lib = state.current().ok_or("No library is open")?;
    tauri::async_runtime::spawn_blocking(move || {
        let matches = devices::match_books(&scan, &lib.catalog, &lib.root);
        let paths: Vec<String> = scan
            .files
            .iter()
            .zip(matches)
            .filter(|(_, m)| m.is_some_and(|(b, _)| book_ids.contains(&b)))
            .map(|(f, _)| f.path.clone())
            .collect();
        let report = devices::transfer::remove(&scan.device, &paths);
        rescanned(&app, &scan.device.root);
        report
    })
    .await
    .map_err(|e| e.to_string())
}

/// Copy device files (paths as listed in `DeviceInfo`) into the open
/// Magnitide library: ones matched to a book add their format to it if it's
/// missing; the rest are added as new books.
#[tauri::command]
pub async fn import_from_device(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    paths: Vec<String>,
) -> CmdResult<magnitide_core::import::AddReport> {
    let scan = state.device(&id)?;
    let lib = state.current().ok_or("No library is open")?;
    let source = scan.clone();
    let report = write_library(&state, move |native| {
        let matches = devices::match_books(&source, &lib.catalog, &lib.root);
        // Only files the scan found, so nothing outside the device is read.
        let files: Vec<_> = source
            .files
            .iter()
            .zip(matches)
            .filter(|(f, _)| paths.contains(&f.path))
            .map(|(f, m)| (f, m.map(|(book, _)| book)))
            .collect();
        devices::transfer::import(native, &source.device, &files)
    })
    .await?;
    let root = scan.device.root.clone();
    tauri::async_runtime::spawn_blocking(move || rescanned(&app, &root)).await.map_err(|e| e.to_string())?;
    Ok(report)
}

/// Eject the device so it can be unplugged. It leaves the list straight away.
#[tauri::command]
pub async fn eject_device(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let root = state.device(&id)?.device.root.clone();
    let target = root.clone();
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Series edited while it was connected.
        write_series(&app2, &target);
        devices::volumes::eject(&target)
    })
    .await
    .map_err(|e| e.to_string())??;
    state.set_devices(state.devices().into_iter().filter(|s| s.device.root != root).collect());
    let _ = app.emit(DEVICES_CHANGED_EVENT, ());
    Ok(())
}

/// Open the device in the file manager.
#[tauri::command]
pub async fn reveal_device(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let root = state.device(&id)?.device.root.clone();
    tauri::async_runtime::spawn_blocking(move || open::that(Path::new(&root)).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}
