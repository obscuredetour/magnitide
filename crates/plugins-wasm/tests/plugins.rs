//! The fixture plugins (tests/fixtures/*, Rust components built here for
//! wasm32-wasip2) installed, called, and made to misbehave: a metadata
//! source, an import hook and a file-metadata plugin.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use magnitide_core::hooks::{ImportHooks, ImportOutcome, MetadataPlugins, Precedence};
use magnitide_core::metadata::{Author, BookMetadata};
use magnitide_plugins_wasm::{Capability, Kind, LibraryAccess, WasmPlugins};
use magnitide_sources::Lookup;

/// Build a fixture component once per test binary (cargo caches it).
fn fixture_component(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let target = root.join("../../target/wasm-fixtures");
    let status = std::process::Command::new(env!("CARGO"))
        .args(["build", "--release", "--target", "wasm32-wasip2", "--manifest-path"])
        .arg(root.join(format!("tests/fixtures/{name}/Cargo.toml")))
        .arg("--target-dir")
        .arg(&target)
        .status()
        .expect("cargo runs");
    assert!(status.success(), "the fixture plugin builds (rustup target add wasm32-wasip2)");
    target.join(format!("wasm32-wasip2/release/magnitide_{}.wasm", name.replace('-', "_")))
}

/// The metadata-source fixture as a `.mgp`, with the capabilities given.
fn mgp(dir: &Path, name: &str, capabilities: &str) -> PathBuf {
    mgp_of(dir, "test-source", "metadata-source", name, capabilities)
}

fn mgp_of(dir: &Path, fixture: &str, kind: &str, name: &str, capabilities: &str) -> PathBuf {
    mgp_with(dir, fixture, kind, name, capabilities, "")
}

/// As `mgp_of`, with more TOML at the manifest's end (its tables).
fn mgp_with(dir: &Path, fixture: &str, kind: &str, name: &str, capabilities: &str, more: &str) -> PathBuf {
    let path = dir.join(format!("{name}.mgp"));
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    zip.start_file("manifest.toml", opts).unwrap();
    write!(
        zip,
        "name = \"{name}\"\nversion = \"1.2.3\"\nauthor = \"Magnitide\"\ndescription = \"Answers from memory\"\napi = \"0.2\"\nkind = \"{kind}\"\ncapabilities = {capabilities}\ncomponent = \"plugin.wasm\"\n{more}"
    )
    .unwrap();
    zip.start_file("plugin.wasm", opts).unwrap();
    zip.write_all(&std::fs::read(fixture_component(fixture)).unwrap()).unwrap();
    zip.start_file("README.md", opts).unwrap();
    zip.write_all(b"a resource beside the component").unwrap();
    zip.finish().unwrap();
    path
}

#[test]
fn a_metadata_source_plugin_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut plugins = WasmPlugins::new(dir.path().join("plugins")).unwrap();
    plugins.set_call_timeout(Duration::from_secs(2));

    // Installing: the manifest read, the component checked, kept under a slug.
    let installed = plugins.install(&mgp(dir.path(), "Magnitide Test Source", "[]")).unwrap();
    assert_eq!(
        (installed.manifest.name.as_str(), installed.slug.as_str(), installed.enabled),
        ("Magnitide Test Source", "magnitide-test-source", true)
    );
    assert_eq!(installed.manifest.kind, Kind::MetadataSource);
    assert!(dir.path().join("plugins/magnitide-test-source/plugin.wasm").is_file());
    assert!(dir.path().join("plugins/magnitide-test-source/README.md").is_file(), "resources come along");
    assert_eq!(plugins.list().len(), 1);
    let (name, _, version) = plugins.info(&installed).unwrap();
    assert_eq!((name.as_str(), version.as_str()), ("Magnitide Test Source", "1.2.3"));

    // A lookup: the plugin's record, as a source record.
    let answers = plugins.identify(&Lookup {
        title: "Project Hail Mary".into(),
        authors: vec!["Andy Weir".into()],
        isbn: None,
        ..Default::default()
    });
    assert_eq!(answers.len(), 1);
    let records = answers[0].1.as_ref().unwrap();
    let r = &records[0];
    assert_eq!(
        (r.source_name.as_str(), r.title.as_str(), r.authors.as_slice()),
        ("Magnitide Test Source", "Project Hail Mary", &["Andy Weir".to_owned()][..])
    );
    assert_eq!(
        (r.publisher.as_deref(), r.published.as_deref(), r.pages),
        (Some("Ballantine Books"), Some("2021-05-04"), Some(496))
    );
    assert_eq!(r.identifiers.get("isbn").map(String::as_str), Some("9780593135204"));
    assert_eq!(r.languages, ["eng"]);
    assert!(r.source.is_none());
    let log = plugins.log("Magnitide Test Source");
    assert!(log.iter().any(|l| l.contains("info: identify") && l.contains("Project Hail Mary")), "{log:?}");

    // Failures are the plugin's own message, a crash, or the deadline; each is just an error.
    let fail = plugins.identify(&Lookup { title: "Fail".into(), ..Default::default() });
    assert_eq!(fail[0].1.as_ref().unwrap_err(), "This source failed on purpose.");
    let panic = plugins.identify(&Lookup { title: "Panic".into(), ..Default::default() });
    assert!(panic[0].1.as_ref().unwrap_err().contains("crashed"), "{panic:?}");
    let started = std::time::Instant::now();
    let looped = plugins.identify(&Lookup { title: "Loop".into(), ..Default::default() });
    assert!(looped[0].1.as_ref().unwrap_err().contains("took too long"), "{looped:?}");
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(plugins.errors().get("Magnitide Test Source").unwrap().contains("took too long"));
    // Still answers afterwards: each call is its own instance.
    assert!(plugins.identify(&Lookup { title: "Dune".into(), ..Default::default() })[0].1.is_ok());

    // No network capability: the fetch is refused, by Magnitide, not the network.
    let fetch = plugins.identify(&Lookup { title: "Fetch".into(), ..Default::default() });
    assert!(fetch[0].1.as_ref().unwrap_err().contains("manifest doesn't declare"), "{fetch:?}");

    // Off: not asked. Removed: gone.
    plugins.set_enabled("Magnitide Test Source", false).unwrap();
    assert!(plugins.identify(&Lookup { title: "Dune".into(), ..Default::default() }).is_empty());
    plugins.remove("Magnitide Test Source").unwrap();
    assert!(plugins.list().is_empty());
    assert!(!dir.path().join("plugins/magnitide-test-source").exists());
}

#[test]
fn the_network_capability_reaches_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let plugins = WasmPlugins::new(dir.path().join("plugins")).unwrap();
    let installed = plugins.install(&mgp(dir.path(), "Networked", "[\"network\"]")).unwrap();
    assert_eq!(installed.manifest.capabilities, [Capability::Network]);
    // example.invalid never resolves: the request went out and failed at the network, not at the gate.
    let fetch = plugins.identify(&Lookup { title: "Fetch".into(), ..Default::default() });
    let err = fetch[0].1.as_ref().unwrap_err();
    assert!(!err.contains("manifest doesn't declare"), "{err}");
}

#[test]
fn bad_packages_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let plugins = WasmPlugins::new(dir.path().join("plugins")).unwrap();
    let junk = dir.path().join("junk.mgp");
    std::fs::write(&junk, b"not a zip").unwrap();
    assert!(plugins.install(&junk).unwrap_err().contains("not a zip"));
    // A zip without a component, and one whose API version is wrong.
    let path = dir.path().join("no-component.mgp");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    zip.start_file("manifest.toml", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(b"name = \"X\"\nversion = \"1\"\napi = \"0.1\"\nkind = \"metadata-source\"\n").unwrap();
    zip.finish().unwrap();
    assert!(plugins.install(&path).unwrap_err().contains("isn't in the zip"));
    let path = dir.path().join("old-api.mgp");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    zip.start_file("manifest.toml", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(b"name = \"X\"\nversion = \"1\"\napi = \"9.9\"\nkind = \"metadata-source\"\n").unwrap();
    zip.finish().unwrap();
    assert!(plugins.install(&path).unwrap_err().contains("built for plugin API 9.9"));
    assert!(plugins.list().is_empty() && !dir.path().join("plugins/x").exists());
}

/// The example plugin (plugins/openlibrary-source), built by
/// scripts/build-plugin.sh, looks a real book up. Needs the network:
/// only with `MAGNITIDE_PLUGIN_NETWORK=1`.
#[test]
fn the_open_library_example_plugin_finds_a_book() {
    if std::env::var("MAGNITIDE_PLUGIN_NETWORK").is_err() {
        eprintln!("skipped: set MAGNITIDE_PLUGIN_NETWORK=1 to ask Open Library through the example plugin");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let status = std::process::Command::new("sh")
        .arg(root.join("scripts/build-plugin.sh"))
        .arg("plugins/openlibrary-source")
        .status()
        .expect("sh runs");
    assert!(status.success(), "the example plugin builds");
    let dir = tempfile::tempdir().unwrap();
    let plugins = WasmPlugins::new(dir.path().join("plugins")).unwrap();
    let installed = plugins.install(&root.join("target/plugins/openlibrary-source.mgp")).unwrap();
    assert_eq!(installed.manifest.capabilities, [Capability::Network]);
    let found = plugins.identify(&Lookup {
        title: "The Hobbit".into(),
        authors: vec!["Tolkien".into()],
        isbn: None,
        ..Default::default()
    });
    let records = found[0].1.as_ref().unwrap_or_else(|e| panic!("{e}\n{:?}", plugins.log("Open Library (plugin)")));
    let hobbit = records.iter().find(|r| r.title.to_lowercase().contains("hobbit")).expect("The Hobbit is found");
    assert!(hobbit.authors.iter().any(|a| a.contains("Tolkien")), "{:?}", hobbit.authors);
    assert!(hobbit.identifiers.iter().any(|(k, _)| k == "openlibrary"));
    assert!(plugins.log("Open Library (plugin)").iter().any(|l| l.contains("GET https://openlibrary.org")));
}

#[test]
fn an_import_hook_rewrites_files_in_its_sandbox() {
    let dir = tempfile::tempdir().unwrap();
    let mut plugins = WasmPlugins::new(dir.path().join("plugins")).unwrap();
    plugins.set_call_timeout(Duration::from_millis(500));
    // A metadata source can't be installed as a hook: wrong world.
    let wrong = plugins.install(&mgp_of(dir.path(), "test-source", "import-hook", "Wrong", "[]")).unwrap_err();
    assert!(wrong.contains("import-hook API"), "{wrong}");
    let hook = plugins.install(&mgp_of(dir.path(), "test-import-hook", "import-hook", "Upper", "[]")).unwrap();
    assert_eq!(
        (hook.manifest.kind, hook.handles.file_types.as_slice()),
        (Kind::ImportHook, &["txt".to_owned(), "mgtest".to_owned()][..])
    );
    assert_eq!(plugins.file_types(), ["mgtest", "txt"], "the extensions become addable");

    // A .mgtest becomes an upper-case .txt the caller must delete.
    let book = dir.path().join("story.mgtest");
    std::fs::write(&book, "once upon a time").unwrap();
    let ImportOutcome::Replaced { path, temporary } = plugins.on_import(&book, "MGTEST") else {
        panic!("{:?}", plugins.on_import(&book, "MGTEST"))
    };
    assert!(temporary);
    assert_eq!(path.extension().unwrap(), "txt");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "ONCE UPON A TIME");
    assert_eq!(std::fs::read_to_string(&book).unwrap(), "once upon a time", "the original is untouched");
    let scratch: Vec<_> = std::fs::read_dir(dir.path().join("plugins/tmp")).unwrap().flatten().collect();
    assert_eq!(scratch.len(), 1, "only the file made survives the call: {scratch:?}");
    assert_eq!(scratch[0].path(), path);
    std::fs::remove_file(&path).unwrap();

    // A plain .txt is left as it is; other formats aren't the hook's business.
    let plain = dir.path().join("plain.txt");
    std::fs::write(&plain, "nothing special").unwrap();
    assert_eq!(plugins.on_import(&plain, "TXT"), ImportOutcome::Unchanged);
    assert_eq!(plugins.on_import(&plain, "EPUB"), ImportOutcome::Unchanged);
    let log = plugins.log("Upper");
    assert!(log.iter().any(|l| l.contains("on-import /in/plain.txt (TXT)")), "{log:?}");

    // Failures: the hook's message, a crash, the deadline; each reported, the file added as it is.
    for (text, expect) in [("FAIL", "failed on purpose"), ("PANIC", "crashed"), ("LOOP", "took too long")] {
        std::fs::write(&plain, text).unwrap();
        let ImportOutcome::Failed(why) = plugins.on_import(&plain, "TXT") else { panic!("{text}") };
        assert!(why.starts_with("Upper: ") && why.contains(expect), "{why}");
    }
    assert!(
        std::fs::read_dir(dir.path().join("plugins/tmp")).unwrap().next().is_none(),
        "scratch folders are cleaned up"
    );
    // Turned off: nothing runs, nothing is addable.
    plugins.set_enabled("Upper", false).unwrap();
    assert!(plugins.file_types().is_empty());
    assert_eq!(plugins.on_import(&plain, "TXT"), ImportOutcome::Unchanged);
}

#[test]
fn a_file_metadata_plugin_reads_and_writes() {
    let dir = tempfile::tempdir().unwrap();
    let plugins = WasmPlugins::new(dir.path().join("plugins")).unwrap();
    let p = plugins.install(&mgp_of(dir.path(), "test-file-metadata", "file-metadata", "Headers", "[]")).unwrap();
    assert_eq!(p.manifest.kind, Kind::FileMetadata);
    let reads: Vec<(&str, bool)> = p.handles.reads.iter().map(|r| (r.format.as_str(), r.overrides)).collect();
    assert_eq!(reads, [("TXT", true), ("MGTEST", false)], "formats are upper-cased");
    assert_eq!(p.handles.writes, ["TXT"]);
    assert_eq!(plugins.reads("TXT"), Some(Precedence::Override));
    assert_eq!(plugins.reads("MGTEST"), Some(Precedence::Fallback));
    assert_eq!(plugins.reads("EPUB"), None);
    assert!(plugins.writes("TXT") && !plugins.writes("MGTEST"));

    let book = dir.path().join("book.txt");
    std::fs::write(&book, "Title: Dune\nAuthor: Frank Herbert\nTag: Classic\nPublished: 1965\nISBN: 9780441013593\n\nThe spice must flow.").unwrap();
    let meta = plugins.read(&book, "TXT").unwrap();
    assert_eq!(meta.title.as_deref(), Some("Dune"));
    assert_eq!(meta.authors, [Author { name: "Frank Herbert".into(), sort: None }]);
    assert_eq!(meta.tags, ["Classic"]);
    assert_eq!(meta.published.map(|d| d.to_string()).as_deref(), Some("1965-01-01"));
    assert_eq!(meta.identifiers.get("isbn").map(String::as_str), Some("9780441013593"));
    assert_eq!(meta.description.as_deref(), Some("The spice must flow."));
    assert_eq!(meta.languages, ["eng"]);

    // Writing: the body is kept, the headers are the metadata given.
    let new = BookMetadata {
        title: Some("Dune Messiah".into()),
        authors: vec![Author { name: "Frank Herbert".into(), sort: Some("Herbert, Frank".into()) }],
        series: Some(("Dune".into(), 2.0)),
        tags: vec!["Classic".into(), "Sequel".into()],
        ..Default::default()
    };
    plugins.write(&book, "TXT", &new).unwrap();
    let text = std::fs::read_to_string(&book).unwrap();
    assert_eq!(
        text,
        "Title: Dune Messiah\nAuthor: Frank Herbert\nSeries: Dune\nIndex: 2\nTag: Classic\nTag: Sequel\n\nThe spice must flow."
    );
    let back = plugins.read(&book, "TXT").unwrap();
    assert_eq!(back.series, Some(("Dune".into(), 2.0)));
    assert!(
        std::fs::read_dir(dir.path().join("plugins/tmp")).unwrap().next().is_none(),
        "scratch folders are cleaned up"
    );
    assert!(plugins.write(&book, "MGTEST", &new).unwrap_err().contains("no plugin writes"));

    // A reader's error is the plugin's message, named.
    std::fs::write(&book, "FAIL").unwrap();
    let err = plugins.read(&book, "TXT").unwrap_err();
    assert_eq!(err, "Headers: This reader failed on purpose.");
    assert_eq!(plugins.errors().get("Headers").map(String::as_str), Some("This reader failed on purpose."));
}

/// The Goodreads plugin (plugins/goodreads-source, the calibre plugin's
/// lookup ported) finds a real book by title and by ISBN. Needs the
/// network: only with `MAGNITIDE_PLUGIN_NETWORK=1`.
#[test]
fn the_goodreads_plugin_finds_a_book() {
    if std::env::var("MAGNITIDE_PLUGIN_NETWORK").is_err() {
        eprintln!("skipped: set MAGNITIDE_PLUGIN_NETWORK=1 to ask Goodreads through the plugin");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let status = std::process::Command::new("sh")
        .arg(root.join("scripts/build-plugin.sh"))
        .arg("plugins/goodreads-source")
        .status()
        .expect("sh runs");
    assert!(status.success(), "the Goodreads plugin builds");
    let dir = tempfile::tempdir().unwrap();
    let plugins = WasmPlugins::new(dir.path().join("plugins")).unwrap();
    plugins.install(&root.join("target/plugins/goodreads-source.mgp")).unwrap();
    let by_title = plugins.identify(&Lookup {
        title: "Project Hail Mary".into(),
        authors: vec!["Andy Weir".into()],
        isbn: None,
        ..Default::default()
    });
    if let Err(e) = &by_title[0].1
        && e.contains("browser check")
    {
        eprintln!("skipped: {e}");
        return;
    }
    let records = by_title[0].1.as_ref().unwrap_or_else(|e| panic!("{e}\n{:?}", plugins.log("Goodreads")));
    let book = &records[0];
    assert_eq!((book.title.as_str(), book.authors.as_slice()), ("Project Hail Mary", &["Andy Weir".to_owned()][..]));
    assert_eq!(book.identifiers.get("goodreads").map(String::as_str), Some("54493401"));
    assert!(book.cover_url.is_some() && book.description_html.is_some());
    let by_isbn = plugins.identify(&Lookup {
        title: String::new(),
        authors: vec![],
        isbn: Some("9780593135204".into()),
        ..Default::default()
    });
    let records = by_isbn[0].1.as_ref().unwrap_or_else(|e| panic!("{e}\n{:?}", plugins.log("Goodreads")));
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].identifiers.get("isbn").map(String::as_str), Some("9780593135204"));
}

/// A book added through the fake library: its files' names and text, the
/// title given, whether to join.
type AddedBook = (Vec<String>, Option<String>, bool);

/// A library of three books in memory, as a library action sees it.
struct FakeLibrary {
    books: std::sync::Mutex<Vec<magnitide_catalog::Book>>,
    dir: PathBuf,
    status: std::sync::Mutex<Vec<String>>,
    formats_added: std::sync::Mutex<Vec<(i64, String, String)>>,
    /// Questions asked, and the scripted answers (a choice index) to give, in order.
    questions: std::sync::Mutex<Vec<String>>,
    answers: std::sync::Mutex<std::collections::VecDeque<Option<u32>>>,
    /// How long each answer takes.
    answer_delay: Duration,
    /// The folder the user picks when asked for one, and why they were asked.
    folder: std::sync::Mutex<Option<PathBuf>>,
    folder_reasons: std::sync::Mutex<Vec<String>>,
    /// The lists shown to pick from (each row as "title|subtitle|note|ticked|disabled"),
    /// and the rows the user picks from each, in order.
    lists: std::sync::Mutex<Vec<Vec<String>>>,
    picks: std::sync::Mutex<std::collections::VecDeque<Option<Vec<u32>>>>,
    /// Books added: the files' names and text, the title given, whether to join.
    added: std::sync::Mutex<Vec<AddedBook>>,
    /// What the user types when asked for a secret.
    secret: std::sync::Mutex<Option<String>>,
    /// The reading log's sessions: (document, started, minutes, progress reached).
    sessions: std::sync::Mutex<Vec<(i64, i64, i64, f64)>>,
}

/// A keychain in memory.
#[derive(Default)]
struct FakeKeychain {
    secrets: std::sync::Mutex<std::collections::BTreeMap<String, String>>,
    /// Refuses to delete.
    stuck: std::sync::atomic::AtomicBool,
}

impl magnitide_plugins_wasm::SecretStore for FakeKeychain {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        Ok(self.secrets.lock().unwrap().get(account).cloned())
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.secrets.lock().unwrap().insert(account.to_owned(), secret.to_owned());
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        if self.stuck.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("the keychain is locked".into());
        }
        self.secrets.lock().unwrap().remove(account);
        Ok(())
    }
}

impl FakeLibrary {
    fn new(dir: &Path) -> Self {
        let book = |id: i64, title: &str, tags: &[&str], txt: Option<&str>| {
            let mut b = magnitide_catalog::Book { id, title: title.into(), ..Default::default() };
            b.tags = tags.iter().map(|t| t.to_string()).collect();
            b.path = format!("Author/{title} ({id})");
            if let Some(text) = txt {
                std::fs::create_dir_all(dir.join(&b.path)).unwrap();
                std::fs::write(dir.join(&b.path).join("book.txt"), text).unwrap();
                b.formats.push(magnitide_catalog::Format {
                    format: "TXT".into(),
                    size: text.len() as u64,
                    name: "book".into(),
                });
            }
            b
        };
        Self {
            books: std::sync::Mutex::new(vec![
                book(1, "Dune", &["unread", "Classic"], Some("the spice must flow")),
                book(2, "Emma", &["unread"], None),
                book(3, "Ulysses", &["Read"], Some("yes I said yes I will Yes")),
            ]),
            dir: dir.to_path_buf(),
            status: Default::default(),
            formats_added: Default::default(),
            questions: Default::default(),
            answers: Default::default(),
            answer_delay: Duration::ZERO,
            folder: Default::default(),
            folder_reasons: Default::default(),
            lists: Default::default(),
            picks: Default::default(),
            added: Default::default(),
            secret: Default::default(),
            sessions: Default::default(),
        }
    }
}

impl magnitide_plugins_wasm::LibraryAccess for FakeLibrary {
    fn fields(&self) -> Result<Vec<magnitide_core::custom::CustomField>, String> {
        Ok(vec![magnitide_core::custom::CustomField {
            id: 1,
            key: "read".into(),
            name: "Read".into(),
            kind: magnitide_core::custom::FieldKind::Bool,
            multiple: false,
            choices: vec![],
            group: None,
        }])
    }

    fn book(&self, id: i64) -> Option<magnitide_catalog::Book> {
        self.books.lock().unwrap().iter().find(|b| b.id == id).cloned()
    }

    fn all_ids(&self) -> Vec<i64> {
        self.books.lock().unwrap().iter().map(|b| b.id).collect()
    }

    fn search(&self, query: &str) -> Result<Vec<i64>, String> {
        let q = magnitide_catalog::search::Query::parse(query).map_err(|e| e.to_string())?;
        Ok(self.books.lock().unwrap().iter().filter(|b| q.matches(b)).map(|b| b.id).collect())
    }

    fn book_edit(&self, id: i64) -> Result<magnitide_core::edit::BookEdit, String> {
        let b = self.book(id).ok_or("no such book")?;
        Ok(magnitide_core::edit::BookEdit {
            title: b.title,
            authors: b.authors,
            tags: b.tags,
            description_html: b.comments,
            series_index: 1.0,
            ..Default::default()
        })
    }

    fn update_book(&self, id: i64, edit: &magnitide_core::edit::BookEdit) -> Result<(), String> {
        let mut books = self.books.lock().unwrap();
        let b = books.iter_mut().find(|b| b.id == id).ok_or("no such book")?;
        b.title = edit.title.clone();
        b.tags = edit.tags.clone();
        b.comments = edit.description_html.clone();
        for (key, value) in &edit.custom {
            match value {
                Some(magnitide_core::custom::FieldValue::Bool(v)) => {
                    b.custom.insert(format!("#{key}"), magnitide_catalog::CustomValue::Bool(*v));
                }
                Some(_) => return Err(format!("unexpected custom value for {key}")),
                None => {
                    b.custom.remove(&format!("#{key}"));
                }
            }
        }
        Ok(())
    }

    fn set_cover(&self, _id: i64, _image: &[u8]) -> Result<(), String> {
        Err("no covers here".into())
    }

    fn format_path(&self, id: i64, format: &str) -> Result<PathBuf, String> {
        let b = self.book(id).ok_or("no such book")?;
        let f = b.formats.iter().find(|f| f.format == format).ok_or_else(|| format!("no {format} file"))?;
        Ok(b.format_path(&self.dir, f))
    }

    fn add_format(&self, id: i64, format: &str, file: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        self.formats_added.lock().unwrap().push((id, format.to_owned(), text));
        Ok(())
    }

    fn status(&self, text: &str) {
        self.status.lock().unwrap().push(text.to_owned());
    }

    fn ask(&self, question: &str, choices: &[String]) -> Option<u32> {
        self.questions.lock().unwrap().push(format!("{question} [{}]", choices.join("/")));
        std::thread::sleep(self.answer_delay);
        self.answers.lock().unwrap().pop_front().flatten()
    }

    fn ask_text(&self, question: &str, placeholder: &str) -> Option<String> {
        self.questions.lock().unwrap().push(format!("{question} ({placeholder})"));
        self.answers.lock().unwrap().pop_front().flatten().map(|_| "Jamie".to_owned())
    }

    fn select(&self, question: &str, items: &[magnitide_plugins_wasm::SelectItem], multiple: bool) -> Option<Vec<u32>> {
        self.questions.lock().unwrap().push(format!("{question} (pick {})", if multiple { "any" } else { "one" }));
        self.lists.lock().unwrap().push(
            items
                .iter()
                .map(|i| {
                    format!(
                        "{}|{}|{}|{}|{}",
                        i.title,
                        i.subtitle,
                        i.note,
                        i.selected,
                        i.disabled.as_deref().unwrap_or("-")
                    )
                })
                .collect(),
        );
        self.picks.lock().unwrap().pop_front().flatten()
    }

    fn ask_secret(&self, question: &str, placeholder: &str) -> Option<String> {
        self.questions.lock().unwrap().push(format!("{question} ({placeholder}, masked)"));
        self.secret.lock().unwrap().clone()
    }

    /// Dune (in the library) and a book the library doesn't have.
    fn reading_books(&self) -> Result<Vec<magnitide_plugins_wasm::LoggedBook>, String> {
        let book = |document, book, title: &str, percent| magnitide_plugins_wasm::LoggedBook {
            document,
            book,
            title: title.into(),
            authors: vec![],
            percent: Some(percent),
            left_secs: None,
            status: None,
            finished: None,
        };
        Ok(vec![book(10, Some(1), "Dune", 40), book(11, None, "Solaris", 5)])
    }

    fn reading_sessions(&self) -> Result<Vec<magnitide_core::readlog::Session>, String> {
        Ok(self
            .sessions
            .lock()
            .unwrap()
            .iter()
            .map(|&(document, started, minutes, reached)| magnitide_core::readlog::Session {
                document,
                source: magnitide_core::readlog::Source::KoReader,
                device: Some("Kobo".into()),
                started,
                ended: started + minutes * 60,
                active_secs: minutes * 60,
                pages: 10,
                start_progress: None,
                end_progress: Some(reached),
            })
            .collect())
    }

    fn pick_folder(&self, reason: &str) -> Option<PathBuf> {
        self.folder_reasons.lock().unwrap().push(reason.to_owned());
        self.folder.lock().unwrap().clone()
    }

    fn find_book(&self, title: &str, _author: Option<&str>) -> Option<i64> {
        self.books.lock().unwrap().iter().find(|b| b.title.eq_ignore_ascii_case(title)).map(|b| b.id)
    }

    fn add_book(
        &self,
        files: &[PathBuf],
        meta: Option<&BookMetadata>,
        join: bool,
    ) -> Result<magnitide_plugins_wasm::BookAdded, String> {
        let title = meta.and_then(|m| m.title.clone());
        let files = files
            .iter()
            .map(|f| {
                let text = std::fs::read_to_string(f).map_err(|e| e.to_string())?;
                Ok(format!("{}: {text}", f.file_name().unwrap().to_string_lossy()))
            })
            .collect::<Result<Vec<String>, String>>()?;
        self.added.lock().unwrap().push((files, title.clone(), join));
        let mut books = self.books.lock().unwrap();
        let id = books.len() as i64 + 1;
        books.push(magnitide_catalog::Book { id, title: title.unwrap_or_default(), ..Default::default() });
        Ok(magnitide_plugins_wasm::BookAdded::New(id))
    }
}

#[test]
fn a_library_action_keeps_secrets_in_the_keychain() {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    let dir = tempfile::tempdir().unwrap();
    let lib = Arc::new(FakeLibrary::new(&dir.path().join("library")));
    let mgp = |name: &str| mgp_of(dir.path(), "test-library-action", "library-action", name, "[]");

    // Nowhere to keep them: an error the plugin can show, not a file.
    let bare = WasmPlugins::new(dir.path().join("bare")).unwrap();
    bare.install(&mgp("Keeper")).unwrap();
    *lib.secret.lock().unwrap() = Some("s3cret-token".into());
    let nowhere = bare.run_action("Keeper", "signin", &[], lib.clone()).unwrap_err();
    assert!(nowhere.contains("no keychain"), "{nowhere}");

    let keychain = Arc::new(FakeKeychain::default());
    let mut plugins = WasmPlugins::new(dir.path().join("plugins")).unwrap();
    plugins.set_secrets(keychain.clone());
    let run = |name: &str, item: &str| plugins.run_action(name, item, &[], lib.clone()).map(|r| r.summary);
    let kept = || keychain.secrets.lock().unwrap().clone();
    plugins.install(&mgp("Keeper")).unwrap();
    plugins.install(&mgp("Other")).unwrap();

    // Dismissed: nothing kept.
    *lib.secret.lock().unwrap() = None;
    assert_eq!(run("Keeper", "signin").unwrap_err(), "No token was given.");
    assert_eq!(run("Keeper", "whoami").unwrap(), "Signed out");
    assert!(kept().is_empty());

    // Typed into a masked field, kept under the plugin's own name, and out of the log and the plugins folder.
    *lib.secret.lock().unwrap() = Some("s3cret-token".into());
    assert_eq!(run("Keeper", "signin").unwrap(), "Signed in");
    assert_eq!(lib.questions.lock().unwrap().last().unwrap(), "Your token? (token, masked)");
    assert_eq!(kept(), [("plugin/keeper/token".to_owned(), "s3cret-token".to_owned())].into());
    assert_eq!(run("Keeper", "whoami").unwrap(), "Signed in, with a token of 12 characters");
    assert!(!plugins.log("Keeper").iter().any(|l| l.contains("s3cret")), "{:?}", plugins.log("Keeper"));
    let on_disk = std::fs::read_to_string(dir.path().join("plugins/plugins.json")).unwrap();
    assert!(on_disk.contains("\"token\"") && !on_disk.contains("s3cret"), "the name is recorded, not the secret");
    let named = |name: &str| plugins.list().into_iter().find(|p| p.manifest.name == name).unwrap().secrets;
    assert_eq!(named("Keeper"), ["token"]);

    // Another plugin sees none of it, even one filed under its own name by someone else.
    assert_eq!(run("Other", "whoami").unwrap(), "Signed out");
    keychain.secrets.lock().unwrap().insert("plugin/other/token".into(), "planted".into());
    assert_eq!(run("Other", "whoami").unwrap(), "Signed out", "only what it kept itself");
    keychain.secrets.lock().unwrap().remove("plugin/other/token");

    // An update keeps it; the plugin can remove it; Settings can clear it.
    plugins.install(&mgp("Keeper")).unwrap();
    assert_eq!(run("Keeper", "whoami").unwrap(), "Signed in, with a token of 12 characters");
    assert_eq!(run("Keeper", "signout").unwrap(), "Signed out");
    assert!(kept().is_empty() && named("Keeper").is_empty());
    assert_eq!(run("Keeper", "signin").unwrap(), "Signed in");
    plugins.clear_secrets("Keeper").unwrap();
    assert!(kept().is_empty() && named("Keeper").is_empty());

    // Removing the plugin deletes its secrets; if the keychain won't, the plugin stays to try again.
    assert_eq!(run("Keeper", "signin").unwrap(), "Signed in");
    keychain.stuck.store(true, Ordering::SeqCst);
    let stuck = plugins.remove("Keeper").unwrap_err();
    assert!(stuck.contains("the keychain is locked"), "{stuck}");
    assert_eq!(named("Keeper"), ["token"]);
    keychain.stuck.store(false, Ordering::SeqCst);
    plugins.remove("Keeper").unwrap();
    assert!(kept().is_empty());
}

#[test]
fn a_library_action_reads_the_reading_log_and_runs_on_a_trigger() {
    use std::sync::Arc;

    use magnitide_plugins_wasm::Trigger;

    let dir = tempfile::tempdir().unwrap();
    let plugins = WasmPlugins::new(dir.path().join("plugins")).unwrap();
    let lib = Arc::new(FakeLibrary::new(&dir.path().join("library")));
    let run = || plugins.run_action("Log", "reading", &[], lib.clone()).map(|r| r.summary);
    let mgp = |caps: &str, more: &str| mgp_with(dir.path(), "test-library-action", "library-action", "Log", caps, more);
    // Noon UTC on three days running: whatever the clock's zone (it's at most
    // 14 hours off), with the day starting at 4 AM each is a day of its own.
    let noon = |day: i64| 1_750_000_000 / 86_400 * 86_400 + day * 86_400 + 12 * 3600;
    *lib.sessions.lock().unwrap() = vec![(10, noon(0), 30, 0.2), (10, noon(1), 45, 0.4), (11, noon(1), 5, 0.05)];

    // The log is the user's: not read without the capability.
    plugins.install(&mgp("[]", "")).unwrap();
    let refused = run().unwrap_err();
    assert!(refused.contains("capabilities = [\"reading-log\"]"), "{refused}");

    plugins.install(&mgp("[\"reading-log\"]", "")).unwrap();
    assert_eq!(
        run().unwrap(),
        "Dune: 75 min over 2 sittings on 2 days, to 40%; \
         Solaris (not in the library): 5 min over 1 sitting on 1 day, to 5%"
    );
    // It remembered where it got to: only what was read since.
    assert_eq!(run().unwrap(), "Nothing new");
    lib.sessions.lock().unwrap().push((10, noon(2), 20, 0.5));
    assert_eq!(run().unwrap(), "Dune: 20 min over 1 sitting on 1 day, to 50%");

    // A trigger names the menu item to run by itself.
    let p = plugins.install(&mgp("[\"reading-log\"]", "[triggers]\nreading-log-changed = \"reading\"\n")).unwrap();
    assert_eq!(p.manifest.triggers, [(Trigger::ReadingLogChanged, "reading".to_owned())].into());
    // One that isn't in the menu, needs a selection, or sits on another kind of plugin is refused.
    let missing = plugins.install(&mgp("[]", "[triggers]\nreading-log-changed = \"nope\"\n")).unwrap_err();
    assert!(missing.contains("isn't in its menu"), "{missing}");
    let selecting = plugins.install(&mgp("[]", "[triggers]\nreading-log-changed = \"read\"\n")).unwrap_err();
    assert!(selecting.contains("needs books selected"), "{selecting}");
    let unknown = plugins.install(&mgp("[]", "[triggers]\nfull-moon = \"reading\"\n")).unwrap_err();
    assert!(unknown.contains("manifest.toml is invalid"), "{unknown}");
    let source = mgp_with(
        dir.path(),
        "test-source",
        "metadata-source",
        "Src",
        "[]",
        "[triggers]\nreading-log-changed = \"x\"\n",
    );
    assert!(plugins.install(&source).unwrap_err().contains("only a library action"));
    assert_eq!(plugins.list()[0].manifest.triggers.len(), 1, "a refused update leaves the plugin as it was");
}

/// The Pagebound plugin (plugins/pagebound-sync), built by
/// scripts/build-plugin.sh, as far as it goes without the network: it
/// installs with its trigger, sends nothing by itself before the user has
/// reviewed a sync, and wants a sign-in before it asks Pagebound anything.
#[cfg(unix)]
#[test]
fn the_pagebound_plugin_waits_for_a_review_and_a_sign_in() {
    use std::sync::Arc;

    use magnitide_plugins_wasm::Trigger;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let status = std::process::Command::new("sh")
        .arg(root.join("scripts/build-plugin.sh"))
        .arg("plugins/pagebound-sync")
        .status()
        .expect("sh runs");
    assert!(status.success(), "the plugin builds");
    let dir = tempfile::tempdir().unwrap();
    let mut plugins = WasmPlugins::new(dir.path().join("plugins")).unwrap();
    let keychain = Arc::new(FakeKeychain::default());
    plugins.set_secrets(keychain.clone());
    let lib = Arc::new(FakeLibrary::new(&dir.path().join("library")));
    let installed = plugins.install(&root.join("target/plugins/pagebound-sync.mgp")).unwrap();
    assert_eq!(installed.manifest.capabilities, [Capability::Network, Capability::ReadingLog]);
    assert_eq!(installed.manifest.triggers, [(Trigger::ReadingLogChanged, "sync".to_owned())].into());
    let run = |item: &str| plugins.run_action("Pagebound", item, &[], lib.clone()).map(|r| r.summary);

    *lib.sessions.lock().unwrap() = vec![(10, 1_750_000_000, 30, 0.2)];
    assert_eq!(run("sync").unwrap(), "Nothing sent to Pagebound: use Review and Sync… once first");
    let unsigned = run("review").unwrap_err();
    assert!(unsigned.contains("Sign in to Pagebound first"), "{unsigned}");
    // Sign-in dismissed at the email: nothing asked for, nothing kept.
    assert_eq!(run("signin").unwrap(), "Not signed in");
    assert!(keychain.secrets.lock().unwrap().is_empty());
    assert_eq!(run("signout").unwrap(), "Signed out of Pagebound");
    assert!(plugins.log("Pagebound").iter().all(|l| !l.contains("http")), "no request was made");
}

#[test]
fn a_library_action_brings_in_books_from_a_folder_the_user_gives() {
    use std::sync::Arc;

    let dir = tempfile::tempdir().unwrap();
    let mut plugins = WasmPlugins::new(dir.path().join("plugins")).unwrap();
    plugins.set_call_timeout(Duration::from_millis(100));
    let lib = Arc::new(FakeLibrary::new(&dir.path().join("library")));
    // A folder of the user's, with a file beside it that was never given.
    let shelf = dir.path().join("Shelf");
    std::fs::create_dir_all(shelf.join("More")).unwrap();
    std::fs::write(shelf.join("dune.txt"), "the spice must flow").unwrap();
    std::fs::write(shelf.join("solaris.txt"), "the ocean").unwrap();
    std::fs::write(shelf.join("valis.txt"), "the empire never ended").unwrap();
    std::fs::write(shelf.join("notes.md"), "not a book").unwrap();
    std::fs::write(dir.path().join("private.txt"), "secret").unwrap();
    let settings = dir.path().join("plugins/bringer/settings.json");
    let run = |item: &str| plugins.run_action("Bringer", item, &[], lib.clone()).map(|r| r.summary);
    let folders = || plugins.list()[0].folders.clone();

    // Without the capability nothing is asked of the user, and nothing read.
    let mgp = |caps: &str| mgp_of(dir.path(), "test-library-action", "library-action", "Bringer", caps);
    plugins.install(&mgp("[\"write-library\"]")).unwrap();
    *lib.folder.lock().unwrap() = Some(shelf.clone());
    assert_eq!(run("bring").unwrap_err(), "No folder was chosen.");
    assert!(lib.folder_reasons.lock().unwrap().is_empty());
    assert!(plugins.log("Bringer").iter().any(|l| l.contains("capabilities = [\"user-files\"]")));

    // With it, but the user declines: no folder, nothing remembered.
    plugins.install(&mgp("[\"write-library\", \"user-files\"]")).unwrap();
    *lib.folder.lock().unwrap() = None;
    assert_eq!(run("bring").unwrap_err(), "No folder was chosen.");
    assert_eq!(lib.folder_reasons.lock().unwrap().as_slice(), ["Where the books to bring in are"]);
    assert!(folders().is_empty() && !settings.exists());

    // The user gives the folder: its text files are listed to pick from, the
    // one already in the library greyed out; the two picked are added.
    *lib.folder.lock().unwrap() = Some(shelf.clone());
    lib.picks.lock().unwrap().extend([Some(vec![2, 1, 0, 9]), None]);
    assert_eq!(run("bring").unwrap(), "Added 2 books");
    assert_eq!(
        lib.lists.lock().unwrap()[0],
        [
            "dune|dune.txt|19 bytes|false|Already in the library",
            "solaris|solaris.txt|9 bytes|true|-",
            "valis|valis.txt|22 bytes|true|-",
        ]
    );
    assert_eq!(lib.questions.lock().unwrap().last().unwrap(), "Which books? (pick any)");
    assert_eq!(
        lib.added.lock().unwrap().as_slice(),
        [
            (vec!["solaris.txt: the ocean".to_owned()], Some("solaris".to_owned()), true),
            (vec!["valis.txt: the empire never ended".to_owned()], Some("valis".to_owned()), true),
        ],
        "in list order; a row that can't be picked and one that isn't there are dropped"
    );
    // The folder is the plugin's from then on, and what it remembered is on disk.
    let given = folders();
    assert_eq!(given.len(), 1);
    assert_eq!(std::fs::canonicalize(&given[0]).unwrap(), std::fs::canonicalize(&shelf).unwrap());
    assert!(std::fs::read_to_string(&settings).unwrap().contains("\"folder\""));
    assert_eq!(plugins.settings_keys("Bringer").unwrap(), ["folder"]);

    // The next run doesn't ask again (and here the user dismisses the list).
    assert_eq!(run("bring").unwrap_err(), "Nothing was picked.");
    assert_eq!(lib.folder_reasons.lock().unwrap().len(), 2, "asked twice so far: declined, then given");
    assert!(lib.lists.lock().unwrap()[1].iter().all(|row| row.ends_with("Already in the library")));

    // Reading: inside the folder yes, beside it no, however the path is written.
    let probe = |path: &Path| {
        let mut kept: std::collections::BTreeMap<String, String> =
            serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
        kept.insert("probe".into(), path.display().to_string());
        std::fs::write(&settings, serde_json::to_vec(&kept).unwrap()).unwrap();
        run("probe")
    };
    assert_eq!(probe(&shelf.join("dune.txt")).unwrap(), "the s");
    let outside = probe(&dir.path().join("private.txt")).unwrap_err();
    assert!(outside.contains("isn't in a folder Bringer was given"), "{outside}");
    let climbing = probe(&shelf.join("More/../../private.txt")).unwrap_err();
    assert!(climbing.contains("isn't in a folder Bringer was given"), "{climbing}");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path().join("private.txt"), shelf.join("link.txt")).unwrap();
        let linked = probe(&shelf.join("link.txt")).unwrap_err();
        assert!(linked.contains("isn't in a folder Bringer was given"), "a link out of the folder: {linked}");
    }

    // An update keeps the folder and the settings; taking the folder back ends the reading.
    plugins.install(&mgp("[\"write-library\", \"user-files\"]")).unwrap();
    assert_eq!(folders(), given);
    assert_eq!(probe(&shelf.join("dune.txt")).unwrap(), "the s");
    plugins.revoke_folder("Bringer", &given[0]).unwrap();
    assert!(folders().is_empty());
    assert!(probe(&shelf.join("dune.txt")).unwrap_err().contains("isn't in a folder"));

    // Settings: the plugin forgets a key; the user clears the rest; removing the plugin removes the file.
    assert_eq!(run("forget").unwrap(), "Remembering: probe");
    plugins.clear_settings("Bringer").unwrap();
    assert!(plugins.settings_keys("Bringer").unwrap().is_empty() && !settings.exists());
    // An update that no longer asks to read folders drops the ones it had.
    *lib.folder.lock().unwrap() = Some(shelf.clone());
    lib.picks.lock().unwrap().push_back(Some(vec![]));
    assert_eq!(run("bring").unwrap(), "Added 0 books");
    assert_eq!(folders().len(), 1);
    plugins.install(&mgp("[\"write-library\"]")).unwrap();
    assert!(folders().is_empty());
    assert!(settings.exists());
    plugins.remove("Bringer").unwrap();
    assert!(!settings.exists());
}

#[test]
fn a_library_action_can_ask_the_user() {
    use std::sync::Arc;

    let dir = tempfile::tempdir().unwrap();
    let mut plugins = WasmPlugins::new(dir.path().join("plugins")).unwrap();
    // Short: the action's deadline is 60 of these, 1.2 s.
    plugins.set_call_timeout(Duration::from_millis(20));
    plugins.install(&mgp_of(dir.path(), "test-library-action", "library-action", "Asker", "[]")).unwrap();
    let mut fake = FakeLibrary::new(&dir.path().join("library"));
    // Answering takes longer than the whole deadline: waiting isn't the plugin's time.
    fake.answer_delay = Duration::from_millis(1500);
    let lib = Arc::new(fake);
    lib.answers.lock().unwrap().extend([Some(0), Some(1), None, Some(0), None]);
    let ask = |item: &str| plugins.run_action("Asker", item, &[1, 2], lib.clone()).map(|r| r.summary);
    assert_eq!(ask("ask").unwrap(), "Tagged");
    assert_eq!(ask("ask").unwrap(), "Skipped");
    assert_eq!(ask("ask").unwrap(), "No answer");
    assert_eq!(ask("name").unwrap(), "Hello, Jamie");
    assert_eq!(ask("name").unwrap(), "Hello, stranger");
    let asked = lib.questions.lock().unwrap().clone();
    assert_eq!(asked[0], "Tag 2 books as read? [Tag/Skip]");
    assert_eq!(asked[3], "What's your name? (Your name)");
    let log = plugins.log("Asker");
    assert!(log.iter().any(|l| l.contains("ask: Tag 2 books as read? → Tag")), "{log:?}");
    assert!(log.iter().any(|l| l.contains("→ dismissed")), "{log:?}");
    // The deadline still holds for the plugin's own time.
    let looped = plugins.run_action("Asker", "loop", &[], lib.clone()).unwrap_err();
    assert!(looped.contains("took too long"), "{looped}");
}

#[test]
fn a_library_action_edits_the_library_through_the_host() {
    use std::sync::Arc;

    let dir = tempfile::tempdir().unwrap();
    let mut plugins = WasmPlugins::new(dir.path().join("plugins")).unwrap();
    plugins.set_call_timeout(Duration::from_millis(100));
    let lib = Arc::new(FakeLibrary::new(&dir.path().join("library")));

    // Without capabilities: reading works, editing is refused by the host.
    let p = plugins.install(&mgp_of(dir.path(), "test-library-action", "library-action", "Reader", "[]")).unwrap();
    let menu: Vec<(&str, &str, bool)> =
        p.handles.menu.iter().map(|m| (m.id.as_str(), m.text.as_str(), m.needs_selection)).collect();
    assert_eq!(menu[..2], [("read", "Mark as Read", true), ("count", "Count Words", true)]);
    assert_eq!(plugins.library_actions().len(), 1);
    let report = plugins.run_action("Reader", "survey", &[], lib.clone()).unwrap();
    assert_eq!((report.summary.as_str(), report.updated.as_slice()), ("3 books, 2 unread", &[][..]));
    let refused = plugins.run_action("Reader", "read", &[1], lib.clone()).unwrap_err();
    assert!(refused.contains("edit the library, which its manifest doesn't declare"), "{refused}");
    assert!(lib.book(1).unwrap().tags.contains(&"unread".to_owned()), "nothing changed");
    assert!(plugins.run_action("Reader", "nothing", &[], lib.clone()).unwrap_err().contains("no menu item"));

    // With them: tags and a custom field set, progress reported, books listed as updated.
    let caps = "[\"write-library\", \"read-files\"]";
    plugins.install(&mgp_of(dir.path(), "test-library-action", "library-action", "Reader", caps)).unwrap();
    let report = plugins.run_action("Reader", "read", &[2, 1], lib.clone()).unwrap();
    assert_eq!(report.summary, "Marked 2 books as read");
    assert_eq!(report.updated, [2, 1], "in the order touched");
    let dune = lib.book(1).unwrap();
    assert_eq!(dune.tags, ["unread", "Classic", "Read"]);
    assert_eq!(dune.custom.get("#read"), Some(&magnitide_catalog::CustomValue::Bool(true)));
    // (The refused run reported its first status before the host said no.)
    assert_eq!(lib.status.lock().unwrap().as_slice(), ["Marking Dune…", "Marking Emma…", "Marking Dune…"]);

    // Book files come through the sandbox; a file the plugin wrote becomes a format.
    let report = plugins.run_action("Reader", "count", &[1, 2, 3], lib.clone()).unwrap();
    assert_eq!(report.summary, "Counted words in 2 books");
    assert_eq!(lib.book(1).unwrap().comments.as_deref(), Some("<p>4 words</p>"));
    assert_eq!(lib.book(3).unwrap().comments.as_deref(), Some("<p>7 words</p>"));
    let added = lib.formats_added.lock().unwrap();
    assert_eq!(added[0], (1, "SHOUT".to_owned(), "THE SPICE MUST FLOW".to_owned()));
    assert_eq!(added.len(), 2);
    drop(added);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("library/Author/Dune (1)/book.txt")).unwrap(),
        "the spice must flow"
    );
    assert!(
        std::fs::read_dir(dir.path().join("plugins/tmp")).unwrap().next().is_none(),
        "scratch folders are cleaned up"
    );

    // Failures: the plugin's message, and the deadline.
    assert_eq!(plugins.run_action("Reader", "fail", &[], lib.clone()).unwrap_err(), "This action failed on purpose.");
    let looped = plugins.run_action("Reader", "loop", &[], lib.clone()).unwrap_err();
    assert!(looped.contains("took too long"), "{looped}");
    let log = plugins.log("Reader");
    assert!(log.iter().any(|l| l.contains("status: Marking Dune…")), "{log:?}");
}
