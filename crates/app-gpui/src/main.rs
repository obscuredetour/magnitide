//! Trial: Magnitide's library views on GPUI Kit, beside the Tauri app, to
//! compare the two on a real library. Read-only: it opens a library, shows it
//! as a table or a cover grid, searches it, and shows a book's details.
//!
//! ```sh
//! cargo run --release -- "<library folder>"
//! # the same library's books copied 500 times in memory, for a large-library feel
//! MAGNITIDE_TRIAL_REPEAT=500 cargo run --release -- "<library folder>"
//! ```

mod details;
mod grid;
mod library;
mod shell;
mod table;

use std::path::PathBuf;

use gpui::*;

fn main() {
    let Some(path) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: magnitide-gpui <library folder>");
        std::process::exit(2);
    };

    gpui::application().with_assets(gpui::assets::Assets).run(move |cx: &mut App| {
        gpui::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1320.), px(840.)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("Magnitide (GPUI trial)".into()), ..Default::default() }),
            app_id: Some("com.magnitide.gpui-trial".into()),
            ..Default::default()
        };
        gpui::open_window(options, cx, move |window, cx| cx.new(|cx| shell::Shell::new(path, window, cx)))
            .detach_and_log_err(cx);
        cx.activate(true);
    });
}
