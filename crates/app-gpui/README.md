# GPUI trial

Magnitide's library views rebuilt on [GPUI Kit](https://github.com/longbridge/gpui-kit) 0.13
and [gpui-rsx](https://github.com/wsafight/gpui-rsx) 0.14, to compare with the Tauri + Solid app
before deciding anything. Read-only, and separate from the main workspace: its own `[workspace]`,
lockfile and toolchain (Rust 1.100.1, which Kit's GPUI snapshot needs).

```sh
cargo run --release -- "<library folder>"
MAGNITIDE_TRIAL_REPEAT=500 cargo run --release -- "<library folder>"   # books copied in memory
```

A Magnitide library is opened through core, so it takes the library lock: close the Tauri app
first, or use a calibre library, which opens read-only.

## A large library for both apps

`make-test-library` writes a small library out as a large calibre library on disk, so the trial
and the Tauri app can open the same folder:

```sh
cargo run --release --bin make-test-library -- "<source library>" "<new folder>" 500
```

Each book is copied 500 times with its own id, folder and uuid. The folders hold links: covers
point to one local copy of the source's covers, formats to the source's files. A book's copies
keep its title, so they sort together; each takes the cover of a different book, so a screenful
shows many covers rather than one book 500 times. From a 104-book
library that's 52,000 books, a 125 MB `metadata.db` and about 20 seconds.

## What it has

- **Table** (`table.rs`): Kit's `DataTable`, virtualized, resizable columns, sorting in Rust with
  `magnitide-catalog` as the app does, cell labels for screen readers.
- **Cover grid** (`grid.rs`): rows of covers in a `uniform_list`, drawn from `cover.jpg` through
  GPUI's image cache, with no thumbnails.
- **Search**: Kit's `Input`, `Query::parse` on every keystroke.
- **Details panel** (`details.rs`): written in gpui-rsx; the description is sanitized HTML drawn by
  Kit's `TextView`.
- **File drop**: dropped files are counted in the status line, not added.

## Still to try

- The edit dialog, and rich-text editing of descriptions on Kit's `editor_host`
- Screen reader behaviour (Orca on Linux, VoiceOver on macOS)
- Thumbnails for the grid, if scrolling a large library with real covers stutters
- Themes from Magnitide's theme files, and the cover colours behind the details panel
