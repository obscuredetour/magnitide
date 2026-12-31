# Magnitide plugins

Magnitide's own plugin API: a plugin is a WebAssembly component that
implements one of the worlds in the `magnitide:plugin` WIT package, packed
with a manifest into a `.mgp` file. It runs sandboxed inside the app, in any
language with a WIT toolchain, and does only what its manifest declares.

This is the forward-looking track beside the calibre plugin host
([calibre-plugins.md](calibre-plugins.md)): calibre plugins run unchanged in
a calibre or in Estuary, Magnitide's compatibility layer; Magnitide plugins are written against
Magnitide directly, are a small fraction of the size, start in
milliseconds, and work the same on the desktop and on a server. Porting a
calibre metadata source is mostly deleting code: the lookup, the record and
HTTP are the API.

## What a plugin can be

| Kind              | World                    | Exports                                   | Where it shows up                                                       |
| ----------------- | ------------------------ | ----------------------------------------- | ----------------------------------------------------------------------- |
| `metadata-source` | `metadata-source-plugin` | `info()`, `identify(lookup)`              | Find Metadata, beside the built-in sources; Settings › Metadata Sources |
| `import-hook`     | `import-hook-plugin`     | `file-types()`, `on-import(file, format)` | Adding books: runs on each file of its types before it's stored         |
| `file-metadata`   | `file-metadata-plugin`   | `reads()`, `read()`, `writes()`, `write()` | Reading a file's metadata when it's added or re-read; writing metadata back into the file |
| `library-action`  | `library-action-plugin`  | `menu()`, `run(item, selection)`          | The book menu, under Plugins, and the toolbar's Plugins button: runs on the selected books |

These mirror calibre's `Source`, `FileTypePlugin` (on import),
`MetadataReaderPlugin`/`MetadataWriterPlugin` and `InterfaceAction`. In
the app the first three are the same `core::hooks` traits and the same
Find Metadata fan-out the calibre host plugs into: Magnitide's own plugins
are asked first, calibre plugins see what they made of a file. A library
action works on the open library directly, through host functions, where
a calibre GUI plugin works on a calibre-format shadow of it. Each kind is
a world; a plugin implements one.

## The API

The interface definitions are in
[`crates/plugin-sdk/wit/plugin.wit`](../crates/plugin-sdk/wit/plugin.wit),
package `magnitide:plugin@0.1.0`. A plugin names the API version it was built
for in its manifest (`api = "0.2"`); the app refuses versions it doesn't
know with a clear message. The API only grows: 0.2 added `settings`,
`secrets`, `files`, `reading`, `library.find`, `library.add-book`,
`ui.select`, `ui.ask-secret` and triggers to 0.1, a plugin
built for 0.1 runs unchanged, and a plugin that uses any of the additions
says `api = "0.2"` so an older Magnitide refuses it by name instead of
failing to load it.

Imports every world gets:

- `settings`: what the plugin remembers between runs, as text under names
  of its own: `get(key)`, `set(key, value)`, `remove(key)`, `keys()`. Kept
  in `settings.json` in the plugin's folder, through updates, until the
  plugin is removed or the user clears it in Settings › Plugins. A key is
  up to 128 bytes, a value 64 KiB, everything together 1 MiB. Anyone with
  the computer can read the file, so keep secrets out of it.
- `secrets`: what mustn't sit in a file (a sign-in's token, an API key):
  `get(key)`, `set(key, value)`, `remove(key)`, kept in the system keychain
  (the macOS Keychain, Windows Credential Manager, the Secret Service on
  Linux) under the plugin's own name. A plugin reads only what it put
  there itself. A value is up to 1024 bytes, and there are at most 32.
  They survive an update, go when the plugin is removed, and Settings ›
  Plugins says how many there are, with Delete. Where no keychain is
  reachable (a headless server, a minimal Linux) every call is an error:
  ask again each run instead. Keep the least that does the job: a token
  that can be revoked, not the password that got it.
- `log.log(level, text)`: lines for the plugin's log, shown in Settings ›
  Plugins. The last 400 lines per plugin are kept.
- `http.fetch(request) -> result<response, string>`: HTTP through
  Magnitide, with its proxy settings and user agent. Needs the `network`
  capability, or every call fails with a message saying so. Responses are
  capped at 20 MB and 30 s; the body comes back whole.

`metadata-source` exports:

- `info() -> source-info`: name, description and version, as shown to the
  user. The manifest's `name` is what Magnitide calls the plugin; `info` is
  what the component says about itself (the app checks they agree at
  install).
- `identify(lookup) -> result<list<book-record>, string>`: the lookup is
  what Find Metadata knows (title, authors, an ISBN when there is one).
  Return records best first; an empty list when nothing matched; an error
  only when the source couldn't be asked. The records join the built-in
  sources' and are ranked together, so a plugin needn't rank against them.

`book-record` has the shape Magnitide's own sources produce: `source-key`
(the source's id for the book), `link`, `title`, `subtitle`, `authors`,
`publisher`, `published` (ISO date or a year), `languages` (ISO 639-2),
`identifiers` (`isbn` as an ISBN-13, or the source's own kind such as
`openlibrary`), `tags`, `description-html` (sanitized by Magnitide),
`cover-url`, `pages`, and `series` with `series-index`. Everything but
the title is optional.

`import-hook` exports:

- `file-types() -> list<string>`: lower-case extensions the hook runs on
  (`"cbz"`), or `"*"` for every file. Extensions Magnitide doesn't know
  become addable as books. Asked once, when the plugin is installed.
- `on-import(file, format) -> result<outcome, string>`: run on a file
  before its metadata is read; `file` is its path in the sandbox
  (`/in/book.cbz`), `format` the upper-case format. Return `unchanged`, or
  `replaced("/out/…")` naming a file the hook wrote under `/out/`; its
  extension decides the format it's added as. An error means the file is
  added as it is and the reason shown. Hooks run in turn, each on what the
  one before made of the file; calibre's file-type plugins come after.

`file-metadata` exports:

- `reads() -> list<reads-format>`: upper-case formats the plugin reads,
  each with a `precedence`: `fallback` (used only for formats Magnitide
  can't read itself) or `override` (used first, Magnitide's reader on
  failure). `writes() -> list<string>`: the formats it writes. Both asked
  once, at install.
- `read(file, format) -> result<book-metadata, string>`: the file is at
  `/in/<name>`, read-only.
- `write(file, format, meta) -> result<_, string>`: the file is a writable
  copy at `/out/<name>`; write into it in place. Magnitide moves it over
  the original only when every writer succeeded, so a failing plugin
  leaves the book as it was.

`book-metadata` is Magnitide's `BookMetadata`: `title`, `authors` (name
and an optional sort form), `series` and `series-index`, `publisher`,
`published` (ISO date or a year), `languages`, `identifiers`,
`description` (HTML or text), `tags`, `cover` (image bytes), `uuids`. All
optional: leave out what the file doesn't say.

`library-action` exports:

- `menu() -> list<menu-item>`: the items (`id`, `text`, `needs-selection`)
  shown under the plugin's name in the book menu and the Plugins button.
  Asked once, at install. One item is shown on its own, several as a
  submenu; an item that needs a selection is greyed out without one.
- `run(item, selection) -> result<string, string>`: run the item on the
  selected books, in list order. Return a line to show when done
  ("Tagged 12 books"); an error is shown as one. The run is a job in
  Magnitide's job bar, with the plugin's status lines as its progress.

An item can also run by itself. The manifest's `[triggers]` table names
the menu item to run when something happens:

```toml
[triggers]
reading-log-changed = "sync"   # the item's id; it must not need a selection
```

`reading-log-changed` is the one trigger so far: the reading log gained
reading, because an e-reader was plugged in or sent its statistics over
Wi-Fi. The item runs a few seconds after the imports settle, as a job like
a menu click, with no books selected; a run still going is left to finish
rather than started again. Settings › Plugins says what a plugin runs by
itself, and turning the plugin off stops it. A triggered run may still ask
questions, so ask only when there's no going on without an answer (a
sign-in that expired), not every time.

A library action imports four more interfaces:

- `library`: the open library. `fields()` (the custom fields), `books(ids)`
  (title, authors, series, publisher, published, rating, languages,
  identifiers, tags, description, formats, cover flag and custom values),
  `all-books()`, `search(query)` in Magnitide's search syntax; then, with
  the `write-library` capability, `edit(id, changes)` (only what's set
  changes; an empty string clears a text, a series with an empty name
  clears the series, rating 0 clears it, a custom value of none clears the
  field), `set-cover(id, image)` and `add-format(id, format, file)` (a
  file the plugin wrote under `/out/`, replacing a format the book has);
  with `read-files`, `open-format(id, format)` puts the book's file in the
  sandbox and returns its `/in/…` path. Edits go through the same paths as
  Magnitide's own editor (names synced, files renamed, write-back), and
  the library view reloads when the action is done.

  Adding a book, also with `write-library`: `add-book(files, meta,
  if-exists)` takes the book's formats as files the plugin wrote under
  `/out/` (one per format) and stores them as adding files does: import
  hooks run, the metadata and cover are read from the best file, the
  folder and file names are Magnitide's. What `meta` sets is used over
  what the file says; pass none to take the file's word. `if-exists` is
  `join` (a book already there with the same title and first author gets
  the formats it lacks, which is what dropping the files on Magnitide
  does) or `add` (a new book regardless). The answer is the book's id and
  what happened: `added`, `joined` or `already-there` (it had every format
  given; nothing was stored). `find(title, author)` says which book `join`
  would pick, so a plugin can show what's already in the library before
  it adds anything.
- `files`: folders on the computer, read-only, with the `user-files`
  capability and only the ones the user gives. `pick-folder(reason)` asks
  for one: Magnitide shows the plugin's name and its reason, then the
  system's folder panel, and returns the path or none. The folder stays
  the plugin's to read on later runs (`folders()` lists them) until the
  user removes it in Settings › Plugins, so remember the path in
  `settings` and ask only when it's gone. `list-folder(path)` gives a
  folder's entries (name, whether it's a folder, size, modified time),
  `read(path, offset, length)` a piece of a file (16 MiB at most a call;
  the SDK's `files::read_all` reads a whole one), and `open(path)` copies
  a file into the sandbox and returns its `/in/…` path, for code that
  wants a real file (a zip reader, a database). Every path is resolved
  first, links included, and refused unless it lands inside a folder the
  user gave. There's nothing to write with.
- `reading`: the reading log, read-only, with the `reading-log`
  capability. `books()` gives every book with reading in it (the log is
  the user's, not a library's, so `book` is the open library's id only
  when it's one of its books; the title and authors are as the reader had
  them), with how far the reader last was, where it stands (`status`:
  reading, finished or on hold, the user's word over the reader's) and
  for a finished book when (`finished`). A sitting never ends at a book's
  very end, since a reader notes the top of the page it's on, so
  `status` is how to tell a book read through from one left at 99%.
  `sessions(document, since)`
  gives the sittings, oldest first, of one book or all, optionally only
  those that ended at or after a time: what recorded each (`koreader`,
  `kobalt`, `kobo`), the device, start and end (seconds since 1970, UTC),
  the time spent on pages, pages read, and progress (0–1) at its start and
  end where the reader knew the book's length. `utc-offset(at)` is how far
  the user's clock was ahead of UTC at a moment, for turning a time into a
  day; the SDK's `reading::local_day(at, day_starts_secs)` does that, with
  the day starting when you say (four in the morning puts reading past
  midnight on the day before). A plugin that sends reading somewhere
  remembers how far it got in `settings` and asks for the sessions since.
- `ui`: `status(text)` for a line of progress, `progress(done, total)`
  for how far along, and questions: `ask(question, choices)` shows the
  choices as buttons and returns the index taken, or none when dismissed;
  `ask-text(question, placeholder)` asks for a line of text;
  `ask-secret(question, placeholder)` for one typed into a masked field
  (a password, a token), which never reaches the plugin's log;
  `select(question, items, multiple)` shows a list to pick rows from and
  returns their indexes. A row has a `title`, a `subtitle` under it, a
  short `note` at its end (a format, a size), whether it starts ticked,
  and a `disabled-reason` for a row that can't be picked ("Already in the
  library"). Up to 5000 rows; the dialog filters them as the user types.
  The action waits; the time it waits isn't counted against its deadline.
  The SDK adds `ui::confirm(question)` for a yes-or-no and
  `ui::item(title)` to start a row. On a server there's nobody to ask, so
  a question is answered by policy (today: dismissed, and no folder is
  given); ask only what the action can do without.

Together these are what bringing books in from somewhere else takes (a
plugged-in e-reader, another app's folder): ask for the folder once, list
what's there, show it with what the library already has greyed out, and
add what the user picks:

```rust
let folder = match settings::get("folder").filter(|f| files::folders().contains(f)) {
    Some(folder) => folder,
    None => {
        let folder = files::pick_folder("Where your e-reader's books are").ok_or("No folder was chosen.")?;
        settings::set("folder", &folder)?;
        folder
    }
};
let found: Vec<files::Entry> = files::list_folder(&folder)?.into_iter().filter(|e| e.name.ends_with(".epub")).collect();
let rows: Vec<SelectItem> = found
    .iter()
    .map(|e| {
        let mut row = ui::item(e.name.trim_end_matches(".epub"));
        row.note = "EPUB".into();
        row.selected = true;
        if library::find(&row.title, None).is_some() {
            row.disabled_reason = Some("Already in the library".into());
        }
        row
    })
    .collect();
for i in ui::select("Which books?", &rows, true).ok_or("Nothing was picked.")? {
    let name = &found[i as usize].name;
    let out = format!("/out/{name}");
    std::fs::copy(files::open(&format!("{folder}/{name}"))?, &out).map_err(|e| e.to_string())?;
    library::add_book(&[out], None, IfExists::Join)?;
}
```

## The sandbox

Each call to a plugin gets a fresh instance: nothing in memory survives
between calls (what should is kept with `settings`), a crash is a plugin
error and not an app crash, and a plugin can't see another's memory. The
instance has:

- no filesystem, no environment, no clock beyond WASI's, no sockets. WASI
  preview 2 is linked for the language runtimes' sake (allocation, random
  numbers, stdio into the log) with nothing preopened, except for a call
  that works on a file: then `/in` holds that one file read-only (a hard
  link into a scratch folder, or a copy across volumes) and `/out` is a
  writable scratch folder, both gone when the call is done (a file the
  plugin handed back lives on until Magnitide has stored it). The plugin
  never sees the library, the file's folder or its siblings. Folders the
  user gave it (`files`) aren't mounted either: it reads them through
  Magnitide, a call at a time, and `files.open` puts a copy under `/in`;
- 256 MB of memory at most;
- 60 s per call, after which it's stopped ("the plugin took too long and
  was stopped"); an import hook gets five minutes, a library action an
  hour;
- only the host functions its capabilities allow.

What a plugin may do is in its manifest and shown in Settings when it's
added. The capabilities are `network` (`http.fetch`), `write-library`
(`library.edit`, `set-cover`, `add-format`, `add-book`), `read-files`
(`library.open-format`), `user-files` (`files`) and `reading-log`
(`reading`). A plugin that asks for nothing can only compute over its
input, read the library's metadata and keep its own settings and secrets.
`user-files` alone opens nothing: each folder is the user's to give, in a
dialog that names the plugin and its reason, and to take back: Settings ›
Plugins lists the folders a plugin may read, each with Remove, and what it
remembers, with Forget.

## Packaging: `.mgp`

A zip with a `manifest.toml` at its root, the component, and anything else
the plugin ships (resources are kept beside the component; a future
`resources` import will read them):

```toml
name = "Open Library (plugin)"       # what Settings and Find Metadata call it
version = "0.1.0"
author = "Magnitide"
description = "Looks books up on Open Library"
api = "0.2"                          # magnitide:plugin API version
kind = "metadata-source"
capabilities = ["network"]           # [] for none
component = "plugin.wasm"            # the component inside the zip
```

Installed plugins live under `<app config>/plugins/<slug>/` (the slug is
the name, lower-cased, non-alphanumerics as dashes: `open-library-plugin`),
with `plugins.json` beside them for the enabled flags and the folders each
was given. Adding a `.mgp` whose name is already installed replaces it (an
update): its `settings.json` is kept, and its folders too while the new
version still declares `user-files`. Removing deletes the folder, settings
included.

## Writing one in Rust

The SDK is [`crates/plugin-sdk`](../crates/plugin-sdk) (`magnitide-plugin-sdk`):
the generated bindings, an export macro and helpers for HTTP and logging.
The example is [`plugins/openlibrary-source`](../plugins/openlibrary-source),
the same lookup as the built-in Open Library source, in ~120 lines:

```rust
use magnitide_plugin_sdk::prelude::*;

struct OpenLibrary;

impl MetadataSource for OpenLibrary {
    fn info() -> SourceInfo {
        SourceInfo { name: "Open Library (plugin)".into(), description: "…".into(), version: "0.1.0".into() }
    }

    fn identify(lookup: Lookup) -> Result<Vec<BookRecord>, String> {
        let url = format!("https://openlibrary.org/search.json?title={}", lookup.title);
        log::info(format!("GET {url}"));
        let body = http::get_with(&url, &[("Accept", "application/json")])?;
        // parse, map to BookRecord…
        Ok(vec![])
    }
}

magnitide_plugin_sdk::export_metadata_source!(OpenLibrary);
```

Start from the template, build and pack:

```bash
rustup target add wasm32-wasip2
scripts/new-plugin.sh plugins/my-source "My Source" metadata-source   # or import-hook, file-metadata, library-action
scripts/build-plugin.sh plugins/my-source                             # → target/plugins/my-source.mgp
scripts/build-plugin.sh plugins/openlibrary-source                    # → target/plugins/openlibrary-source.mgp
```

The template ([`plugins/template`](../plugins/template)) holds a manifest,
a skeleton of each kind under `kinds/`, a README for the plugin's own
repository and a GitHub workflow that builds the `.mgp` on every push and
attaches it to a release on a `v*` tag. Outside this repository, the SDK
is a git dependency on it (see the template's `Cargo.toml`).

To check and run a package without the app, the host crate's `mgp` tool:

```bash
cargo run -p magnitide-plugins-wasm --bin mgp -- check target/plugins/my-source.mgp
cargo run -p magnitide-plugins-wasm --bin mgp -- identify target/plugins/my-source.mgp "Dune" "Frank Herbert"
cargo run -p magnitide-plugins-wasm --bin mgp -- read target/plugins/my-format.mgp book.cbz
cargo run -p magnitide-plugins-wasm --bin mgp -- hook target/plugins/my-hook.mgp book.epub
```

It installs the package into a temporary folder with the capabilities its
manifest asks for, prints the manifest and what the component handles
(`check`), or runs it, with the plugin's log after the answer.

An import hook or a file-metadata plugin implements `ImportHook` or
`FileMetadata` from the same prelude and is exported with
`export_import_hook!` or `export_file_metadata!`. It reads and writes
the file with `std::fs` at the paths it's given (`/in/…`, `/out/…`). A
library action implements `LibraryAction` (`export_library_action!`) and
calls `library::books`, `library::edit`, `ui::status` and the rest from
the prelude. The fixtures in `crates/plugins-wasm/tests/fixtures` are the
smallest examples of each.

The plugin's `Cargo.toml` is its own workspace (`[workspace]`), with
`crate-type = ["cdylib"]` and the SDK as a path or git dependency. Any crate
that compiles for `wasm32-wasip2` without threads or sockets is usable
(`serde_json`, `scraper`, `regex`…). `opt-level = "s"` and `strip = true`
keep the component small (the example is 64 KB zipped).

## Porting a calibre plugin

[`plugins/goodreads-source`](../plugins/goodreads-source) is the calibre
Goodreads metadata source ([kiwidude's](https://github.com/kiwidude68/calibre_plugins/tree/main/goodreads), GPL-3.0) ported: the same search on
goodreads.com, the same book data read from the page's embedded JSON, in
a few hundred lines of Rust instead of a plugin that needs calibre's
`Source`, `browser()`, lxml and a worker thread per result. What carried
over is the knowledge (the search URL, which results to trust, where the
data sits on the page); what fell away is the framework. Two habits from
the port:

- keep the parsing in a module with no bindings in it, tested natively
  with `cargo test` on saved pages (`tests/fixtures`), and gate the
  export macro on `target_arch = "wasm32"` so the native build links;
- rank the search results yourself (title words, author, popularity):
  Magnitide ranks records across sources, but which pages to fetch is the
  plugin's call.

Other languages: anything that produces a component from the WIT
(`componentize-py`, `jco` for JavaScript, TinyGo's `wit-bindgen-go`) works
the same way; the manifest and `.mgp` are identical.

## Testing

`cargo test -p magnitide-plugins-wasm` builds four fixture plugins for
`wasm32-wasip2` (the target must be installed), one per kind, and runs
them through the host: installing, a lookup, an import hook that rewrites
a file into another format (and checks its sandbox has nothing else in
it), a file-metadata plugin reading and writing, a library action editing
an in-memory library (refused without `write-library`, book files through
the sandbox, a format added), an action that brings books in from a folder
(refused without `user-files`, declined, given, a list picked from, books
added, the folder and settings remembered and kept through an update,
paths outside the folder refused however they're written, the folder
taken back), secrets (asked for in a masked field, kept in a keychain
under the plugin's name and out of its log and files, unseen by another
plugin, deleted with the plugin), the reading log (refused without
`reading-log`, summed up by book and day, only what's new the next time)
and triggers (checked against the menu at install), errors, a panic, a
runaway loop that the deadline stops, the network gate, bad packages.
`MAGNITIDE_PLUGIN_NETWORK=1` adds a test that builds the example plugin and
asks Open Library through it.

## In the app

`crates/plugins-wasm` is the host: the engine (wasmtime), the manifest and
registry, capability gating, the host functions, the per-call file sandbox
and the limits; it implements `core::hooks::ImportHooks` and
`MetadataPlugins`, and runs library actions over a `LibraryAccess` the
app provides. The app keeps one `WasmPlugins` beside the calibre
`Plugins`: Find Metadata asks both, `AppHooks` fans adding and metadata
reading/writing out to both (Magnitide's plugins first), the plugin menus
show Magnitide's actions first and calibre's after, and Settings ›
Plugins lists Magnitide plugins first, calibre plugins below, each with
what it handles. The TypeScript side sees `NativePlugin` (`manifest`,
`slug`, `enabled`, `handles`, `folders`, and the names of its `secrets`).
The app gives the host its keychain (`set_secrets`) and the reading log
(through `LibraryAccess`), and runs triggered items from the UI when the
`reading-log-changed` event arrives.
