//! Timings for comparing this app with the GPUI trial (crates/app-gpui) on
//! the same library. Printed to stderr only when `MAGNITIDE_TIMING` is set,
//! each line stamped with the milliseconds since launch:
//!
//! ```sh
//! MAGNITIDE_TIMING=1 ./target/release/magnitide "<library folder>"
//! ```
//!
//! A library folder given on the command line is opened at startup instead of
//! the last one used, so both apps can be started on the same folder.

use std::fmt::Display;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Instant;

static LAUNCH: OnceLock<Instant> = OnceLock::new();

/// Call first thing in `main`: timings count from here.
pub fn launched() {
    LAUNCH.get_or_init(Instant::now);
}

pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("MAGNITIDE_TIMING").is_some())
}

pub fn log(line: impl Display) {
    if enabled() {
        let since = LAUNCH.get().map(|t| t.elapsed().as_millis()).unwrap_or_default();
        eprintln!("[timing +{since} ms] {line}");
    }
}

/// The UI asks once whether to time its own work.
#[tauri::command]
pub fn timing_enabled() -> bool {
    enabled()
}

/// A timing measured in the UI (round trips, painting), printed with the rest.
#[tauri::command]
pub fn log_timing(line: String) {
    log(format_args!("ui: {line}"));
}

/// The library folder given on the command line, if any. Flags such as the
/// autostart's background argument aren't folders, so they're skipped.
#[tauri::command]
pub fn startup_library() -> Option<String> {
    std::env::args_os().skip(1).map(PathBuf::from).find(|p| p.is_dir()).map(|p| p.display().to_string())
}
