//! KOReader's reading statistics over Wi-Fi. Its statistics plugin syncs its
//! database (`statistics.sqlite3`) with a folder in "cloud storage", and
//! WebDAV is one kind: it downloads the folder's copy, merges that with its
//! own, and uploads the result. This is that folder, at `/dav`: just enough
//! WebDAV for KOReader to choose it (PROPFIND) and to fetch and replace that
//! one file (GET, and PUT with the `If-Match` it sends so two devices don't
//! overwrite each other). Nothing else can be stored here.
//!
//! The file is kept as uploaded, one per user name, outside any library, so
//! several devices signed in alike sync with each other through it as they
//! would through any WebDAV server. Each upload is handed to whoever serves
//! the library ([`crate::Source::statistics_received`]) to read into the
//! reading log.
//!
//! Signing in is the rest of the server's: HTTP Basic, and with a server
//! password set, any user name with that password. Without one it's open.
//! User names only keep people's files apart.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use base64::Engine;
use chrono::{DateTime, Utc};

use crate::{Body, Reply, authorized, util};

/// Where the folder is served: KOReader's WebDAV address is the server's, with this.
const PREFIX: &str = "/dav";
/// The one file kept (KOReader's name for it).
const FILE: &str = "statistics.sqlite3";
/// The largest upload taken. Years of reading come to a few megabytes.
pub const MAX_BODY: u64 = 256 * 1024 * 1024;
/// How an SQLite database starts.
const SQLITE: &[u8] = b"SQLite format 3\0";

/// A WebDAV request: what the routes need from HTTP.
pub struct DavRequest<'a> {
    pub method: &'a str,
    /// Undecoded, without the query.
    pub path: &'a str,
    pub authorization: Option<&'a str>,
    pub if_match: Option<&'a str>,
    pub body: &'a mut dyn Read,
}

/// A statistics file just uploaded, for whoever serves the library to read.
#[derive(Debug, Clone, PartialEq)]
pub struct Received {
    pub user: String,
    pub file: PathBuf,
}

/// Whether `path` is in the WebDAV folder.
pub fn is_dav_path(path: &str) -> bool {
    path.strip_prefix(PREFIX).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The uploaded files: a folder with one per user name.
pub struct StatsStore {
    dir: PathBuf,
    /// Held while a file is checked and replaced.
    writing: Mutex<()>,
    /// Tells partial uploads apart.
    uploads: AtomicU64,
}

impl StatsStore {
    pub fn new(dir: &Path) -> Self {
        Self { dir: dir.to_owned(), writing: Mutex::new(()), uploads: AtomicU64::new(0) }
    }

    /// A user's file, whether or not there is one yet.
    fn file(&self, user: &str) -> PathBuf {
        self.dir.join(folder_name(user)).join(FILE)
    }
}

/// A folder name for a user name, whatever is in it: letters, digits and
/// hyphens as they are, every other byte as `_` and its hex.
fn folder_name(user: &str) -> String {
    let mut name = String::with_capacity(user.len() + 1);
    for b in user.bytes().take(64) {
        if b.is_ascii_alphanumeric() || b == b'-' {
            name.push(b as char);
        } else {
            name.push_str(&format!("_{b:02x}"));
        }
    }
    if name.is_empty() { "_".to_owned() } else { name }
}

/// The user name in a Basic `Authorization` header ("" without one).
fn user_of(authorization: Option<&str>) -> String {
    authorization
        .and_then(|a| a.strip_prefix("Basic "))
        .and_then(|encoded| base64::engine::general_purpose::STANDARD.decode(encoded.trim()).ok())
        .map(|decoded| {
            let name = decoded.split(|&b| b == b':').next().unwrap_or_default();
            String::from_utf8_lossy(name).into_owned()
        })
        .unwrap_or_default()
}

/// A file's validator: it changes whenever the file is replaced.
fn etag(file: &Path) -> Option<String> {
    let meta = std::fs::metadata(file).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("\"{:x}-{modified:x}\"", meta.len()))
}

fn text(status: u16, message: &str) -> Reply {
    Reply::new(status, "text/plain; charset=utf-8", message)
}

/// A path as an href: each part encoded, slashes kept.
fn href(path: &str) -> String {
    path.split('/').map(util::percent_encode).collect::<Vec<_>>().join("/")
}

/// One `<response>` of a PROPFIND reply: a folder, or (`file`) the file there.
fn entry(path: &str, file: Option<&Path>) -> String {
    let props = match file.and_then(|f| std::fs::metadata(f).ok()) {
        Some(meta) => {
            let modified = meta
                .modified()
                .map(|t| DateTime::<Utc>::from(t).format("%a, %d %b %Y %H:%M:%S GMT").to_string())
                .unwrap_or_default();
            format!(
                "<D:resourcetype/><D:getcontentlength>{}</D:getcontentlength><D:getlastmodified>{modified}</D:getlastmodified>",
                meta.len()
            )
        }
        None => "<D:resourcetype><D:collection/></D:resourcetype>".to_owned(),
    };
    format!(
        "<D:response><D:href>{}</D:href><D:propstat><D:prop>{props}</D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>",
        href(path)
    )
}

/// Answer a WebDAV request. The upload, when it was one that was taken.
pub fn handle(req: &mut DavRequest, store: Option<&StatsStore>, password: Option<&str>) -> (Reply, Option<Received>) {
    let Some(store) = store else {
        return (text(404, "Reading statistics aren't taken here."), None);
    };
    if !authorized(password, req.authorization) {
        let reply = text(401, "This library needs its password.")
            .header("WWW-Authenticate", "Basic realm=\"Magnitide\", charset=\"UTF-8\"");
        return (reply, None);
    }
    let user = user_of(req.authorization);
    let file = store.file(&user);
    let path = util::percent_decode(req.path);
    // Whatever folder it's in: KOReader has its user choose one, and they're all this one.
    let names_file = !path.ends_with('/') && path.rsplit('/').next() == Some(FILE);
    let folder = path.trim_end_matches('/');

    let reply = match req.method {
        "OPTIONS" => text(200, "").header("DAV", "1").header("Allow", "OPTIONS, PROPFIND, GET, HEAD, PUT"),
        "PROPFIND" if names_file && !file.is_file() => text(404, "No statistics have been sent yet."),
        "PROPFIND" => {
            let entries = if names_file {
                entry(&path, Some(&file))
            } else if file.is_file() {
                format!("{}{}", entry(&format!("{folder}/"), None), entry(&format!("{folder}/{FILE}"), Some(&file)))
            } else {
                entry(&format!("{folder}/"), None)
            };
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?><D:multistatus xmlns:D=\"DAV:\">{entries}</D:multistatus>"
            );
            Reply::new(207, "application/xml; charset=utf-8", xml)
        }
        "GET" | "HEAD" if names_file => match etag(&file) {
            Some(tag) => Reply {
                status: 200,
                content_type: "application/vnd.sqlite3".to_owned(),
                headers: vec![("ETag".to_owned(), tag)],
                body: Body::File(file),
            },
            None => text(404, "No statistics have been sent yet."),
        },
        "GET" | "HEAD" => text(404, "Only KOReader's statistics.sqlite3 is kept here."),
        "PUT" if names_file => return put(req, store, &user, &file),
        "PUT" | "MKCOL" | "DELETE" | "MOVE" | "COPY" | "PROPPATCH" => {
            text(403, "Only KOReader's statistics.sqlite3 is kept here.")
        }
        _ => text(405, "Not something this folder does.").header("Allow", "OPTIONS, PROPFIND, GET, HEAD, PUT"),
    };
    (reply, None)
}

/// Replace a user's file with the request's body, if it's an SQLite database
/// and (with `If-Match`) the file is still the one the sender last fetched.
fn put(req: &mut DavRequest, store: &StatsStore, user: &str, file: &Path) -> (Reply, Option<Received>) {
    let failed = |e: std::io::Error| (text(500, &format!("The file couldn't be saved: {e}.")), None);
    let Some(dir) = file.parent() else { return (text(500, "No folder to save in."), None) };
    if let Err(e) = std::fs::create_dir_all(dir) {
        return failed(e);
    }
    // Taken in beside the file first, so a broken upload never replaces it.
    let part = dir.join(format!("{FILE}.part{}", store.uploads.fetch_add(1, Ordering::Relaxed)));
    let taken = (|| {
        let mut out = File::create(&part)?;
        let mut head = [0u8; 16];
        let mut body = req.body.take(MAX_BODY + 1);
        let read = read_up_to(&mut body, &mut head)?;
        out.write_all(&head[..read])?;
        let rest = std::io::copy(&mut body, &mut out)?;
        out.sync_all()?;
        Ok::<_, std::io::Error>((head[..read] == *SQLITE, read as u64 + rest))
    })();
    let reply = match taken {
        Err(e) => failed(e),
        Ok((_, size)) if size > MAX_BODY => (text(413, "That file is too large."), None),
        Ok((false, _)) => (text(415, "That isn't KOReader's statistics database."), None),
        Ok((true, _)) => {
            let _writing = store.writing.lock().unwrap_or_else(|e| e.into_inner());
            let current = etag(file);
            // KOReader sends the validator of the copy it merged with; a
            // weak one compares as its strong form here, as KOReader means it.
            let expected = req.if_match.map(|t| t.trim().trim_start_matches("W/").trim_start_matches("w/"));
            if expected.is_some_and(|t| t != "*" && Some(t) != current.as_deref()) {
                (text(412, "The statistics here changed since they were fetched."), None)
            } else {
                match std::fs::rename(&part, file) {
                    Ok(()) => {
                        let status = if current.is_some() { 204 } else { 201 };
                        let mut reply = text(status, "");
                        if let Some(tag) = etag(file) {
                            reply = reply.header("ETag", tag);
                        }
                        (reply, Some(Received { user: user.to_owned(), file: file.to_owned() }))
                    }
                    Err(e) => failed(e),
                }
            }
        }
    };
    let _ = std::fs::remove_file(&part);
    reply
}

/// Fill `buf` as far as the reader goes; how much was read.
fn read_up_to(reader: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut read = 0;
    while read < buf.len() {
        match reader.read(&mut buf[read..])? {
            0 => break,
            n => read += n,
        }
    }
    Ok(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DB: &[u8] = b"SQLite format 3\0 pages";
    /// "jamie:pw" and "sam:pw".
    const JAMIE: &str = "Basic amFtaWU6cHc=";
    const SAM: &str = "Basic c2FtOnB3";

    fn ask(
        store: &StatsStore,
        method: &str,
        path: &str,
        auth: Option<&str>,
        if_match: Option<&str>,
        mut body: &[u8],
    ) -> (Reply, Option<Received>) {
        let mut req = DavRequest { method, path, authorization: auth, if_match, body: &mut body };
        handle(&mut req, Some(store), Some("pw"))
    }

    fn tag(reply: &Reply) -> String {
        reply.headers.iter().find(|(k, _)| k == "ETag").map(|(_, v)| v.clone()).expect("an ETag")
    }

    #[test]
    fn paths() {
        assert!(is_dav_path("/dav") && is_dav_path("/dav/") && is_dav_path("/dav/x/statistics.sqlite3"));
        assert!(!is_dav_path("/davenport") && !is_dav_path("/opds"));
        // A user name can't leave its folder or collide with another's.
        assert_eq!(folder_name("jamie"), "jamie");
        assert_eq!(folder_name("../x"), "_2e_2e_2fx");
        assert_eq!(folder_name(""), "_");
        assert_ne!(folder_name("a_b"), folder_name("a b"));
    }

    #[test]
    fn koreader_syncs_through_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = StatsStore::new(dir.path());
        let file = "/dav/statistics.sqlite3";

        // Signing in is the server's password, whatever the user name.
        assert_eq!(ask(&store, "GET", file, None, None, b"").0.status, 401);
        assert_eq!(ask(&store, "GET", file, Some("Basic amFtaWU6bm8="), None, b"").0.status, 401);

        // Choosing the folder, before anything is in it: just the folder.
        let (list, _) = ask(&store, "PROPFIND", "/dav/", Some(JAMIE), None, b"");
        assert_eq!(list.status, 207);
        assert!(list.text().contains("<D:href>/dav/</D:href>") && !list.text().contains(FILE), "{}", list.text());

        // A first sync: nothing to merge with (404), then the upload, with no If-Match.
        assert_eq!(ask(&store, "GET", file, Some(JAMIE), None, b"").0.status, 404);
        let (put, received) = ask(&store, "PUT", file, Some(JAMIE), None, DB);
        assert_eq!(put.status, 201);
        let received = received.expect("the upload is passed on");
        assert_eq!(received.user, "jamie");
        assert_eq!(std::fs::read(&received.file).unwrap(), DB);
        let first = tag(&put);

        // The next: fetched with its validator, replaced only while that still holds.
        let (got, _) = ask(&store, "GET", file, Some(JAMIE), None, b"");
        assert_eq!((got.status, tag(&got)), (200, first.clone()));
        assert!(matches!(&got.body, Body::File(f) if f == &received.file));
        let newer = [DB, b" and more"].concat();
        let (put, received) = ask(&store, "PUT", file, Some(JAMIE), Some(&format!("W/{first}")), &newer);
        assert_eq!(put.status, 204);
        assert!(received.is_some());
        assert_ne!(tag(&put), first);
        // Another device that merged with the older copy is told to fetch again.
        let (stale, received) = ask(&store, "PUT", file, Some(JAMIE), Some(&first), DB);
        assert_eq!(stale.status, 412);
        assert!(received.is_none());
        assert_eq!(std::fs::read(store.file("jamie")).unwrap(), newer);

        // The folder now lists the file, in whatever folder KOReader was pointed at.
        let (list, _) = ask(&store, "PROPFIND", "/dav/my%20stats", Some(JAMIE), None, b"");
        assert!(list.text().contains("<D:href>/dav/my%20stats/statistics.sqlite3</D:href>"), "{}", list.text());
        assert!(list.text().contains(&format!("<D:getcontentlength>{}</D:getcontentlength>", newer.len())));

        // Someone else's is their own.
        assert_eq!(ask(&store, "GET", file, Some(SAM), None, b"").0.status, 404);

        // Nothing else is kept, and nothing that isn't a database.
        assert_eq!(ask(&store, "PUT", "/dav/notes.txt", Some(JAMIE), None, DB).0.status, 403);
        assert_eq!(ask(&store, "MKCOL", "/dav/new", Some(JAMIE), None, b"").0.status, 403);
        let (bad, received) = ask(&store, "PUT", file, Some(JAMIE), None, b"<html>not a database</html>");
        assert_eq!(bad.status, 415);
        assert!(received.is_none());
        assert_eq!(std::fs::read(store.file("jamie")).unwrap(), newer, "a refused upload replaces nothing");
        let left: Vec<_> =
            std::fs::read_dir(dir.path().join("jamie")).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, vec![std::ffi::OsString::from(FILE)], "no partial uploads left behind");
    }

    #[test]
    fn off_without_a_folder() {
        let mut body: &[u8] = b"";
        let mut req = DavRequest { method: "GET", path: "/dav/", authorization: None, if_match: None, body: &mut body };
        assert_eq!(handle(&mut req, None, None).0.status, 404);
    }
}
