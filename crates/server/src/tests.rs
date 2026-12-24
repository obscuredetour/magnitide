use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use magnitide_catalog::{Book, BookId, Catalog, Format};

use super::*;

/// Copies the library was told were downloaded: book, format, fingerprint, by whom.
type Copies = Arc<Mutex<Vec<(BookId, String, String, String)>>>;

struct Lib {
    root: PathBuf,
    catalog: Catalog,
    copies: Copies,
}

impl Served for Lib {
    fn name(&self) -> &str {
        "Test Library"
    }
    fn root(&self) -> &Path {
        &self.root
    }
    fn catalog(&self) -> &Catalog {
        &self.catalog
    }
    fn copy_served(&self, book: BookId, format: &str, fingerprint: &str, by: &str) {
        self.copies.lock().unwrap().push((book, format.to_owned(), fingerprint.to_owned(), by.to_owned()));
    }
}

#[derive(Default)]
struct Fixed {
    lib: Option<Arc<dyn Served>>,
    /// Positions the source was told were synced.
    synced: Arc<Mutex<Vec<kosync::Synced>>>,
}

impl Source for Fixed {
    fn current(&self) -> Option<Arc<dyn Served>> {
        self.lib.clone()
    }
    fn position_synced(&self, user: &str, position: &kosync::Position) {
        self.synced.lock().unwrap().push(kosync::Synced { user: user.to_owned(), position: position.clone() });
    }
}

fn book(id: i64, title: &str, author: &str) -> Book {
    Book {
        id,
        title: title.into(),
        sort: None,
        authors: vec![author.into()],
        author_sort: None,
        series: None,
        series_index: 1.0,
        series_end: None,
        more_series: vec![],
        collects: vec![],
        collected_in: vec![],
        tags: vec![],
        shelves: vec![],
        publisher: None,
        rating: None,
        languages: vec![],
        identifiers: BTreeMap::new(),
        comments: None,
        timestamp: None,
        pubdate: None,
        last_modified: None,
        path: format!("{author}/{title} ({id})"),
        uuid: None,
        has_cover: false,
        formats: vec![],
        custom: BTreeMap::new(),
    }
}

fn write_epub(path: &Path) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    let files = [
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        ),
        (
            "OEBPS/content.opf",
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier><dc:title>Dune</dc:title><dc:language>en</dc:language></metadata><manifest><item id="c1" href="c1.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c1"/></spine></package>"#,
        ),
        (
            "OEBPS/c1.xhtml",
            r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>1</title></head><body><p>A beginning is a very delicate time.</p></body></html>"#,
        ),
    ];
    for (name, text) in files {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

/// A library of 30 books: "Dune" (EPUB, cover, on a shelf, in a series) and
/// 29 PDFs by one author.
fn fixture() -> (tempfile::TempDir, Arc<dyn Source>) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    let mut dune = book(1, "Dune", "Frank Herbert");
    dune.series = Some("Dune".into());
    dune.shelves = vec!["To Read".into()];
    dune.comments = Some("<p>Spice <b>&amp;</b> sand</p><script>alert(1)</script>".into());
    dune.has_cover = true;
    dune.formats = vec![Format { format: "EPUB".into(), size: 0, name: "Dune - Frank Herbert".into() }];
    let book_dir = dune.dir(&root);
    std::fs::create_dir_all(&book_dir).unwrap();
    write_epub(&dune.format_path(&root, &dune.formats[0]));
    let cover = image::RgbImage::from_pixel(600, 900, image::Rgb([200, 30, 30]));
    cover.save(book_dir.join("cover.jpg")).unwrap();

    let mut books = vec![dune];
    for i in 2..=30 {
        let mut b = book(i, &format!("Manual {i:02}"), "Ann <Admin>");
        b.formats = vec![Format { format: "PDF".into(), size: 4, name: "m".into() }];
        let path = b.format_path(&root, &b.formats[0]);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"%PDF").unwrap();
        books.push(b);
    }
    let lib = Lib { root, catalog: Catalog::new(None, vec![], books, vec![]), copies: Copies::default() };
    (dir, Arc::new(Fixed { lib: Some(Arc::new(lib)), synced: Default::default() }))
}

/// [`fixture`], with what the library and source are told: downloaded copies and synced positions.
fn fixture_told() -> (tempfile::TempDir, Arc<Fixed>, Copies) {
    let (dir, source) = fixture();
    let lib = source.current().unwrap();
    let copies = Copies::default();
    let told = Lib { root: lib.root().to_path_buf(), catalog: lib.catalog().clone(), copies: copies.clone() };
    (dir, Arc::new(Fixed { lib: Some(Arc::new(told)), synced: Default::default() }), copies)
}

fn get(source: &Arc<dyn Source>, cache: &Path, target: &str) -> Reply {
    handle(&Request::new(target, "Mozilla/5.0"), source.as_ref(), cache)
}

#[test]
fn web_pages() {
    let (dir, source) = fixture();
    let cache = dir.path().join("cache");

    let home = get(&source, &cache, "/");
    assert_eq!(home.status, 200);
    assert!(home.content_type.starts_with("text/html"));
    assert!(home.text().contains("Test Library") && home.text().contains("action=\"/search\""));
    assert!(!home.text().contains("<script"), "no scripts on the page");

    // 30 books, 25 a page; titles sort "Dune" first.
    let all = get(&source, &cache, "/books").text();
    assert!(all.contains("href=\"/book/1\"") && all.contains("/books?page=2"));
    assert!(all.contains("Ann &lt;Admin&gt;"), "escaped");
    assert!(all.contains("href=\"/download/1/EPUB\""), "EPUB first for a non-Kobo browser");
    let second = get(&source, &cache, "/books?page=2").text();
    assert!(second.contains("Manual 30") && second.contains("/books?page=1") && !second.contains("page=3"));

    let search = get(&source, &cache, "/search?q=herbert").text();
    assert!(search.contains("Dune") && !search.contains("Manual"));
    assert_eq!(get(&source, &cache, "/search?q=bogus:x").status, 400);

    let shelves = get(&source, &cache, "/shelves").text();
    assert!(shelves.contains("href=\"/shelf?name=To%20Read\""));
    let shelf = get(&source, &cache, "/shelf?name=To%20Read").text();
    assert!(shelf.contains("Dune") && !shelf.contains("Manual"));
    assert!(get(&source, &cache, "/series?name=Dune").text().contains("/book/1"));
    assert!(get(&source, &cache, "/author?name=Frank+Herbert").text().contains("/book/1"));
    assert!(get(&source, &cache, "/authors").text().contains("Ann &lt;Admin&gt;"));

    let page = get(&source, &cache, "/book/1").text();
    assert!(page.contains("<b>&amp;</b>") && !page.contains("alert"), "description sanitized");
    assert!(page.contains("/download/1/KEPUB"), "a KEPUB is offered from the EPUB");
    assert!(get(&source, &cache, "/book/2").text().contains("No description available"));

    assert_eq!(get(&source, &cache, "/book/99").status, 404);
    assert_eq!(get(&source, &cache, "/nope").status, 404);
}

#[test]
fn kobo_gets_kepub() {
    let (dir, source) = fixture();
    let cache = dir.path().join("cache");
    let kobo = Request::new(
        "/books",
        "Mozilla/5.0 (Linux; U; Android 2.0; en-us;) AppleWebKit/538.1 (KHTML, like Gecko) Version/4.0 Mobile Safari/538.1 (Kobo Touch 0377/4.38.23171)",
    );
    assert!(handle(&kobo, source.as_ref(), &cache).text().contains("href=\"/download/1/KEPUB\""));

    let reply = get(&source, &cache, "/download/1/kepub");
    assert_eq!(reply.status, 200, "{}", reply.text());
    let Body::File(path) = &reply.body else { panic!("a file") };
    assert!(path.starts_with(&cache) && path.to_string_lossy().ends_with(".kepub.epub"));
    let disposition = reply.headers.iter().find(|(k, _)| k == "Content-Disposition").unwrap();
    assert!(disposition.1.contains("Dune - Frank Herbert.kepub.epub"));
    // Kobo spans went in, and a second request reuses the conversion.
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name("OEBPS/c1.xhtml").unwrap().read_to_string(&mut text).unwrap();
    assert!(text.contains("koboSpan"));
    let again = get(&source, &cache, "/download/1/KEPUB");
    assert!(matches!(&again.body, Body::File(p) if p == path));

    let pdf = get(&source, &cache, "/download/2/PDF");
    assert_eq!(pdf.content_type, "application/pdf");
    assert_eq!(get(&source, &cache, "/download/2/KEPUB").status, 404, "no EPUB to make one from");
    assert_eq!(get(&source, &cache, "/download/2/../../etc").status, 404);
}

#[test]
fn downloads_and_synced_positions_reach_the_library() {
    use magnitide_core::fingerprint::partial_md5;
    use md5::{Digest, Md5};
    let (dir, source, copies) = fixture_told();
    let cache = dir.path().join("cache");
    let lib = source.current().unwrap();
    let dune = lib.catalog().get(1).unwrap();
    let epub = dune.format_path(lib.root(), &dune.formats[0]);

    // Each download tells the library the copy's fingerprint and who fetched it.
    let koreader = Request::new("/download/1/EPUB", "KOReader/2025.04 (Kobo Libra 2)");
    assert_eq!(handle(&koreader, source.as_ref(), &cache).status, 200);
    let kobo = Request::new("/download/1/KEPUB", "Mozilla/5.0 (Linux; U; Android 2.0) (Kobo Touch 0377/4.38.23171)");
    let reply = handle(&kobo, source.as_ref(), &cache);
    let Body::File(kepub) = &reply.body else { panic!("a file") };
    let missing = Request::new("/download/99/PDF", "KOReader/2025.04");
    assert_eq!(handle(&missing, source.as_ref(), &cache).status, 404, "no such book, nothing told");
    let told = copies.lock().unwrap().clone();
    assert_eq!(
        told,
        vec![
            (1, "EPUB".to_owned(), partial_md5(&epub).unwrap(), "KOReader".to_owned()),
            (1, "KEPUB".to_owned(), partial_md5(kepub).unwrap(), "Kobo".to_owned()),
        ]
    );
    assert_ne!(told[0].2, told[1].2, "the converted copy has a fingerprint of its own");

    // A synced position is passed on with its user name, once it's saved.
    let config = Config {
        port: 0,
        password: None,
        cache_dir: cache,
        sync_db: Some(dir.path().join("sync.sqlite")),
        stats_dir: None,
    };
    let server = Server::start(config, source.clone()).unwrap();
    let port = server.port();
    let key: String = Md5::digest(b"x").iter().map(|b| format!("{b:02x}")).collect();
    let auth = format!("x-auth-user: jamie\r\nx-auth-key: {key}\r\n");
    let body = format!(
        r#"{{"document":"{}","progress":"12","percentage":0.42,"device":"Kobo Libra 2","device_id":"D1"}}"#,
        told[1].2
    );
    let put = http(
        port,
        &format!(
            "PUT /syncs/progress HTTP/1.0\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ),
    );
    assert!(put.contains(" 200 "), "{put}");
    let bad = http(port, &format!("PUT /syncs/progress HTTP/1.0\r\n{auth}Content-Length: 4\r\n\r\nnope"));
    assert!(bad.contains(" 403 "), "{bad}");
    server.stop();
    let synced = source.synced.lock().unwrap();
    assert_eq!(synced.len(), 1, "only the saved one");
    assert_eq!(synced[0].user, "jamie");
    assert_eq!((synced[0].position.document.as_str(), synced[0].position.percentage), (told[1].2.as_str(), 0.42));
    assert_eq!(synced[0].position.device, "Kobo Libra 2");
}

#[test]
fn covers_and_thumbnails() {
    let (dir, source) = fixture();
    let cache = dir.path().join("cache");
    let thumb = get(&source, &cache, "/thumb/1");
    assert_eq!(thumb.status, 200);
    let Body::File(path) = &thumb.body else { panic!("a file") };
    assert!(path.starts_with(&cache));
    let (w, h) = image::image_dimensions(path).unwrap();
    assert!(w <= 200 && h <= 300, "{w}x{h}");
    assert!(matches!(get(&source, &cache, "/cover/1").body, Body::File(p) if !p.starts_with(&cache)));
    assert_eq!(get(&source, &cache, "/cover/2").status, 404);
}

#[test]
fn opds_feeds() {
    let (dir, source) = fixture();
    let cache = dir.path().join("cache");

    let root = get(&source, &cache, "/opds");
    assert!(root.content_type.contains("kind=navigation"));
    let root = root.text();
    roxmltree::Document::parse(&root).unwrap();
    assert!(root.contains("href=\"/opds/books\"") && root.contains("href=\"/opds/search.xml\""));

    let books = get(&source, &cache, "/opds/books");
    assert!(books.content_type.contains("kind=acquisition"));
    let books = books.text();
    let doc = roxmltree::Document::parse(&books).unwrap();
    let entries: Vec<_> = doc.descendants().filter(|n| n.has_tag_name("entry")).collect();
    assert_eq!(entries.len(), 25);
    assert!(books.contains("rel=\"next\" href=\"/opds/books?page=2\""));
    let dune = entries[0];
    let links: Vec<(&str, &str)> = dune
        .children()
        .filter(|n| n.has_tag_name("link"))
        .map(|n| (n.attribute("rel").unwrap(), n.attribute("href").unwrap()))
        .collect();
    assert!(links.contains(&("http://opds-spec.org/acquisition", "/download/1/EPUB")));
    assert!(links.contains(&("http://opds-spec.org/image/thumbnail", "/thumb/1")));
    let summary = dune.children().find(|n| n.has_tag_name("summary")).unwrap().text().unwrap();
    assert_eq!(summary, "Dune #1 — Spice & sand");

    let shelves = get(&source, &cache, "/opds/shelves").text();
    roxmltree::Document::parse(&shelves).unwrap();
    assert!(shelves.contains("href=\"/opds/shelf?name=To%20Read\""));
    roxmltree::Document::parse(&get(&source, &cache, "/opds/authors").text()).unwrap();
    let search = get(&source, &cache, "/opds/search?q=dune").text();
    assert!(search.contains("<title>Dune</title>") && !search.contains("Manual"));
    let open_search = get(&source, &cache, "/opds/search.xml").text();
    assert!(open_search.contains("template=\"/opds/search?q={searchTerms}\""));
    assert_eq!(get(&source, &cache, "/opds/book/1").status, 404, "books are entries, not pages, in OPDS");
}

#[test]
fn no_library() {
    let source: Arc<dyn Source> = Arc::new(Fixed::default());
    assert_eq!(get(&source, Path::new("/nonexistent"), "/").status, 503);
}

#[test]
fn passwords() {
    use base64::Engine;
    let basic = |s: &str| format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(s));
    assert!(authorized(None, None));
    assert!(authorized(Some(""), None), "an empty password is none");
    assert!(!authorized(Some("hunter2"), None));
    assert!(authorized(Some("hunter2"), Some(&basic("kobo:hunter2"))));
    assert!(authorized(Some("hunter2"), Some(&basic(":hunter2"))));
    assert!(!authorized(Some("hunter2"), Some(&basic("kobo:hunter3"))));
    assert!(!authorized(Some("hunter2"), Some(&basic("hunter2"))));
    assert!(!authorized(Some("hunter2"), Some("Bearer hunter2")));
}

fn http(port: u16, request: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out
}

#[test]
fn over_a_socket() {
    let (dir, source) = fixture();
    let config = Config {
        port: 0,
        password: Some("pw".into()),
        cache_dir: dir.path().join("cache"),
        sync_db: Some(dir.path().join("sync.sqlite")),
        stats_dir: Some(dir.path().join("stats")),
    };
    let server = Server::start(config, source).unwrap();
    let port = server.port();
    assert_ne!(port, 0);

    let denied = http(port, "GET / HTTP/1.0\r\n\r\n");
    assert!(denied.starts_with("HTTP/1.1 401") || denied.starts_with("HTTP/1.0 401"), "{denied}");
    assert!(denied.contains("WWW-Authenticate: Basic"));

    let ok = http(port, "GET /opds HTTP/1.0\r\nAuthorization: Basic OnB3\r\n\r\n");
    assert!(ok.contains(" 200 ") && ok.contains("X-Content-Type-Options: nosniff") && ok.contains("<feed"), "{ok}");

    let post = http(port, "POST / HTTP/1.0\r\nAuthorization: Basic OnB3\r\nContent-Length: 0\r\n\r\n");
    assert!(post.contains(" 405 "), "{post}");

    let file = http(port, "GET /download/2/PDF HTTP/1.0\r\nAuthorization: Basic OnB3\r\n\r\n");
    assert!(file.contains("Content-Type: application/pdf") && file.ends_with("%PDF"), "{file}");

    // KOReader's statistics folder takes its one file, with the password ("jamie:pw").
    let denied = http(port, "PROPFIND /dav/ HTTP/1.0\r\nDepth: 1\r\nContent-Length: 0\r\n\r\n");
    assert!(denied.contains(" 401 "), "{denied}");
    let auth = "Authorization: Basic amFtaWU6cHc=\r\n";
    let empty = http(port, &format!("PROPFIND /dav/ HTTP/1.0\r\n{auth}Depth: 1\r\nContent-Length: 0\r\n\r\n"));
    assert!(empty.contains(" 207 ") && empty.contains("<D:href>/dav/</D:href>"), "{empty}");
    let none = http(port, &format!("GET /dav/statistics.sqlite3 HTTP/1.0\r\n{auth}\r\n"));
    assert!(none.contains(" 404 "), "{none}");
    let db = "SQLite format 3\0 and the rest";
    let put =
        http(port, &format!("PUT /dav/statistics.sqlite3 HTTP/1.0\r\n{auth}Content-Length: {}\r\n\r\n{db}", db.len()));
    assert!(put.contains(" 201 ") && put.contains("ETag: \""), "{put}");
    let got = http(port, &format!("GET /dav/statistics.sqlite3 HTTP/1.0\r\n{auth}\r\n"));
    assert!(got.contains(" 200 ") && got.contains("ETag: \"") && got.ends_with(db), "{got}");
    assert_eq!(std::fs::read(dir.path().join("stats/jamie/statistics.sqlite3")).unwrap(), db.as_bytes());
    server.stop();
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "stopped");

    // The port is free straight away, so the app can restart on it.
    let (_dir2, source) = fixture();
    let again = Config { port, password: None, cache_dir: dir.path().join("cache"), sync_db: None, stats_dir: None };
    Server::start(again, source).expect("restarts on the same port").stop();
}

#[test]
fn sync_over_a_socket() {
    use md5::{Digest, Md5};
    let (dir, source) = fixture();
    let db = dir.path().join("sync.sqlite");
    let config = Config {
        port: 0,
        password: Some("pw".into()),
        cache_dir: dir.path().join("cache"),
        sync_db: Some(db.clone()),
        stats_dir: None,
    };
    let server = Server::start(config, source).unwrap();
    let port = server.port();
    let key: String = Md5::digest(b"pw").iter().map(|b| format!("{b:02x}")).collect();

    // KOReader's headers, no Basic auth; its URL ends in "/", hence "//".
    let auth = format!("x-auth-user: jamie\r\nx-auth-key: {key}\r\nAccept: application/vnd.koreader.v1+json\r\n");
    let ok = http(port, &format!("GET //users/auth HTTP/1.0\r\n{auth}\r\n"));
    assert!(ok.contains(" 200 ") && ok.contains(r#"{"authorized":"OK"}"#), "{ok}");
    let body = r#"{"document":"0123456789abcdef0123456789abcdef","progress":"/body/DocFragment[3]/body/p[1]/text().0","percentage":0.25,"device":"KOReader","device_id":"D1"}"#;
    let put = http(
        port,
        &format!(
            "PUT /syncs/progress HTTP/1.0\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ),
    );
    assert!(put.contains(" 200 ") && put.contains("Content-Type: application/json"), "{put}");
    let got = http(port, &format!("GET /syncs/progress/0123456789abcdef0123456789abcdef HTTP/1.0\r\n{auth}\r\n"));
    assert!(got.contains(r#""percentage":0.25"#) && got.contains("DocFragment[3]"), "{got}");
    // The wrong password is refused, with KOReader's error shape.
    let wrong = http(port, "GET /users/auth HTTP/1.0\r\nx-auth-user: jamie\r\nx-auth-key: 00\r\n\r\n");
    assert!(wrong.contains(" 401 ") && wrong.contains(r#""code":2001"#), "{wrong}");
    // Writes stay limited to sync: the catalogue still refuses them.
    let post = http(port, "POST /books HTTP/1.0\r\nAuthorization: Basic OnB3\r\nContent-Length: 0\r\n\r\n");
    assert!(post.contains(" 405 "), "{post}");
    server.stop();
    // Positions outlive the server.
    let store = kosync::SyncStore::open(&db).unwrap();
    assert_eq!(store.entries().unwrap()[0].position.percentage, 0.25);
}
