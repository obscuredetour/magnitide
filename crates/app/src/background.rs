//! Serving with the window closed (Settings › Library Server): with "Keep serving
//! when the window is closed" on and the server running, closing the window hides
//! it instead of quitting, and a tray icon (a menu-bar extra on macOS) shows that
//! Magnitide is still serving, with Open Magnitide, the server's address and Quit.
//! On macOS the Dock icon goes while no window is open (the Accessory activation
//! policy) and comes back with the window.
//!
//! Only the window goes: the library stays open (and locked), and devices, jobs
//! and plugins carry on as before. Quitting from the tray, ⌘Q or an update's
//! restart goes through `RunEvent::ExitRequested` like any other quit (see main).
//!
//! "Start at login" registers Magnitide with the system (tauri-plugin-autostart)
//! to run with [`BACKGROUND_ARG`]; a launch with it, while background serving is
//! on, opens straight to the tray.
//!
//! The window is never hidden without a tray icon to bring it back: where there's
//! no tray (a Linux desktop without libayatana-appindicator), closing quits.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Window, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
use ts_rs::TS;

use crate::commands::CmdResult;

/// What a launch at login passes, so it can open to the tray.
pub const BACKGROUND_ARG: &str = "--background";

/// The app's one window (tauri.conf.json).
const MAIN_WINDOW: &str = "main";

const TRAY_ID: &str = "magnitide";
const OPEN_ID: &str = "tray-open";
const ADDRESS_ID: &str = "tray-address";
const QUIT_ID: &str = "tray-quit";

#[derive(Serialize, Deserialize, Default, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Closing the window hides it while the server runs. Off unless turned on.
    pub keep_serving: bool,
}

/// What closing the window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Close {
    Quit,
    Hide,
}

/// Closing hides the window only when the user asked for that, there's a server
/// to keep up, and a tray icon to bring the window back from.
pub fn on_close(keep_serving: bool, serving: bool, tray: bool) -> Close {
    if keep_serving && serving && tray { Close::Hide } else { Close::Quit }
}

/// Whether a launch opens straight to the tray: one at login (with
/// [`BACKGROUND_ARG`]) while background serving and the server are on and
/// there's a tray, unless it's the restart after an update (which the user
/// started from the window, and expects back).
pub fn start_hidden<I, S>(args: I, keep_serving: bool, server_enabled: bool, tray: bool, after_update: bool) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let at_login = args.into_iter().any(|a| a.as_ref() == BACKGROUND_ARG);
    at_login && keep_serving && server_enabled && tray && !after_update
}

/// The tray's address line: where the web page is, or the port when this
/// computer isn't on a network.
fn address_label(port: u16, ip: Option<String>) -> String {
    match ip {
        Some(ip) => format!("Serving at http://{ip}:{port}/"),
        None => format!("Serving on port {port}"),
    }
}

struct Tray {
    icon: TrayIcon,
    address: MenuItem<tauri::Wry>,
}

/// Background serving's state, managed by the app.
pub struct Background {
    keep_serving: AtomicBool,
    /// Whether the server was running at the last refresh. Kept here so closing
    /// the window (on the main thread) never waits on the server's lock, which
    /// is held while it stops.
    serving: AtomicBool,
    tray: Mutex<Option<Tray>>,
}

/// What Settings shows.
#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundStatus {
    keep_serving: bool,
    /// Why closing the window can't leave Magnitide serving here (no tray), if it can't.
    no_tray: Option<String>,
    /// Magnitide starts when the user logs in.
    start_at_login: bool,
}

fn settings_path(app: &AppHandle) -> PathBuf {
    app.path().app_config_dir().unwrap_or_default().join("background.json")
}

fn load_settings(app: &AppHandle) -> Settings {
    fs::read(settings_path(app)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_settings(app: &AppHandle, s: &Settings) -> CmdResult<()> {
    let path = settings_path(app);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(&path, serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Written before an update installs: the relaunch (which carries this launch's
/// arguments, [`BACKGROUND_ARG`] too) opens the window.
fn update_marker(app: &AppHandle) -> PathBuf {
    app.path().app_config_dir().unwrap_or_default().join("show-window-after-update")
}

/// The next launch opens the window, whatever its arguments (see updates.rs).
pub fn show_after_update(app: &AppHandle) {
    let path = update_marker(app);
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, b"");
}

/// The update didn't install after all: launches go back to normal.
pub fn forget_show_after_update(app: &AppHandle) {
    let _ = fs::remove_file(update_marker(app));
}

/// Why there's no tray icon here, if there isn't. On Linux the tray needs
/// libayatana-appindicator (or the older libappindicator), loaded when the
/// first icon is made, and Tauri gives up the whole app if it's missing; so
/// look for it first.
#[cfg(target_os = "linux")]
fn no_tray() -> Option<&'static str> {
    use std::sync::OnceLock;
    static MISSING: OnceLock<bool> = OnceLock::new();
    const LIBRARIES: [&str; 4] = [
        "libayatana-appindicator3.so.1",
        "libappindicator3.so.1",
        "libayatana-appindicator3.so",
        "libappindicator3.so",
    ];
    // SAFETY: the same libraries the tray would load (libappindicator-sys), for
    // the same purpose; loading them runs only their own initialisers.
    let missing = *MISSING.get_or_init(|| !LIBRARIES.iter().any(|l| unsafe { libloading::Library::new(l) }.is_ok()));
    missing.then_some(
        "This desktop has no tray (install libayatana-appindicator for one), so closing the window quits Magnitide.",
    )
}

#[cfg(not(target_os = "linux"))]
fn no_tray() -> Option<&'static str> {
    None
}

/// Set up at launch: the settings, and whether to open to the tray. False
/// means the window should be shown now.
pub fn init(app: &AppHandle) -> bool {
    let settings = load_settings(app);
    let after_update = fs::remove_file(update_marker(app)).is_ok();
    let hidden = start_hidden(
        std::env::args(),
        settings.keep_serving,
        crate::server::enabled(app),
        no_tray().is_none(),
        after_update,
    );
    app.manage(Background {
        keep_serving: AtomicBool::new(settings.keep_serving),
        serving: AtomicBool::new(false),
        tray: Mutex::new(None),
    });
    #[cfg(target_os = "macos")]
    if hidden {
        let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    }
    hidden
}

/// Bring the tray in line with the settings and the server, after either
/// changes. It may wait on the server's lock: call it off the main thread.
/// With no tray left, a hidden window comes back.
pub fn refresh(app: &AppHandle) {
    let port = crate::server::running_port(app);
    app.state::<Background>().serving.store(port.is_some(), Ordering::SeqCst);
    let label = port.map(|p| address_label(p, magnitide_server::lan_addresses().lan.first().map(|ip| ip.to_string())));
    let handle = app.clone();
    // Tray icons are made and changed on the main thread.
    let _ = app.run_on_main_thread(move || update_tray(&handle, label));
}

fn update_tray(app: &AppHandle, serving: Option<String>) {
    let state = app.state::<Background>();
    let wanted = state.keep_serving.load(Ordering::SeqCst) && serving.is_some() && no_tray().is_none();
    let mut tray = state.tray.lock().unwrap_or_else(|e| e.into_inner());
    if wanted {
        if tray.is_none() {
            match build_tray(app) {
                Ok(t) => *tray = Some(t),
                Err(e) => eprintln!("making the tray icon: {e}"),
            }
        }
        if let (Some(t), Some(label)) = (tray.as_ref(), serving) {
            let _ = t.address.set_text(label);
        }
    } else if let Some(t) = tray.take() {
        let _ = t.icon.set_visible(false);
        app.remove_tray_by_id(TRAY_ID);
    }
    let has_tray = tray.is_some();
    drop(tray);
    let hidden = app.get_webview_window(MAIN_WINDOW).is_some_and(|w| !w.is_visible().unwrap_or(true));
    if !has_tray && hidden {
        show_window(app);
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<Tray> {
    let open = MenuItem::with_id(app, OPEN_ID, "Open Magnitide", true, None::<&str>)?;
    let address = MenuItem::with_id(app, ADDRESS_ID, "Serving", false, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT_ID, "Quit Magnitide", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &address, &PredefinedMenuItem::separator(app)?, &quit])?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Magnitide is serving your library")
        .menu(&menu)
        // macOS menu-bar extras open their menu on a click; elsewhere a click
        // opens the window and the menu is on the right button.
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN_ID => show_window(app),
            // Through RunEvent::ExitRequested, so plugins hear the library close.
            QUIT_ID => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event
                && !cfg!(target_os = "macos")
            {
                show_window(tray.app_handle());
            }
        });
    // macOS: a template image (icons/tray.svg) it tints for light and dark menu
    // bars. Elsewhere the app's own colours, which read on any panel.
    if cfg!(target_os = "macos") {
        builder = builder.icon(Image::from_bytes(include_bytes!("../icons/tray.png"))?).icon_as_template(true);
    } else if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let icon = builder.build(app)?;
    Ok(Tray { icon, address })
}

/// Show the window (from the tray, the Dock, or a relaunch), and on macOS its Dock icon.
pub fn show_window(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Closing the window: hidden instead, when background serving says so.
pub fn window_event(window: &Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else { return };
    if window.label() != MAIN_WINDOW {
        return;
    }
    let state = window.state::<Background>();
    let tray = state.tray.lock().unwrap_or_else(|e| e.into_inner()).is_some();
    let close = on_close(state.keep_serving.load(Ordering::SeqCst), state.serving.load(Ordering::SeqCst), tray);
    if close == Close::Hide {
        api.prevent_close();
        let _ = window.hide();
        #[cfg(target_os = "macos")]
        let _ = window.app_handle().set_activation_policy(tauri::ActivationPolicy::Accessory);
    }
}

fn status(app: &AppHandle) -> BackgroundStatus {
    BackgroundStatus {
        keep_serving: app.state::<Background>().keep_serving.load(Ordering::SeqCst),
        no_tray: no_tray().map(str::to_owned),
        start_at_login: app.autolaunch().is_enabled().unwrap_or(false),
    }
}

#[tauri::command]
pub async fn background_status(app: AppHandle) -> CmdResult<BackgroundStatus> {
    tauri::async_runtime::spawn_blocking(move || status(&app)).await.map_err(|e| e.to_string())
}

/// Turn "Keep serving when the window is closed" on or off.
#[tauri::command]
pub async fn set_keep_serving(app: AppHandle, on: bool) -> CmdResult<BackgroundStatus> {
    tauri::async_runtime::spawn_blocking(move || {
        save_settings(&app, &Settings { keep_serving: on })?;
        app.state::<Background>().keep_serving.store(on, Ordering::SeqCst);
        refresh(&app);
        Ok(status(&app))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Turn "Start at login" on or off.
#[tauri::command]
pub async fn set_start_at_login(app: AppHandle, on: bool) -> CmdResult<BackgroundStatus> {
    tauri::async_runtime::spawn_blocking(move || {
        let autostart = app.autolaunch();
        let done = if on { autostart.enable() } else { autostart.disable() };
        done.map_err(|e| format!("Couldn’t change starting at login: {e}"))?;
        Ok(status(&app))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_hides_only_when_serving_with_a_tray() {
        assert_eq!(on_close(true, true, true), Close::Hide);
        assert_eq!(on_close(false, true, true), Close::Quit, "setting off");
        assert_eq!(on_close(true, false, true), Close::Quit, "server off or failed");
        assert_eq!(on_close(true, true, false), Close::Quit, "no tray to come back from");
        assert_eq!(on_close(false, false, false), Close::Quit);
    }

    #[test]
    fn opens_to_the_tray_only_at_login_with_everything_on() {
        let login = ["/Applications/Magnitide.app/Contents/MacOS/magnitide", BACKGROUND_ARG];
        let plain = ["/Applications/Magnitide.app/Contents/MacOS/magnitide"];
        assert!(start_hidden(login, true, true, true, false));
        assert!(!start_hidden(plain, true, true, true, false), "opened by hand");
        assert!(!start_hidden(login, false, true, true, false), "background serving off");
        assert!(!start_hidden(login, true, false, true, false), "server off");
        assert!(!start_hidden(login, true, true, false, false), "no tray");
        assert!(!start_hidden(login, true, true, true, true), "restart after an update");
    }

    #[test]
    fn settings_default_off_and_round_trip() {
        assert_eq!(Settings::default(), Settings { keep_serving: false });
        // A file from before the setting, or a damaged one, reads as off.
        assert_eq!(serde_json::from_str::<Settings>("{}").unwrap(), Settings::default());
        let on = Settings { keep_serving: true };
        let json = serde_json::to_string(&on).unwrap();
        assert_eq!(json, r#"{"keepServing":true}"#);
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), on);
    }

    #[test]
    fn address_label_says_where() {
        assert_eq!(address_label(8180, Some("192.168.1.20".into())), "Serving at http://192.168.1.20:8180/");
        assert_eq!(address_label(8180, None), "Serving on port 8180");
    }
}
