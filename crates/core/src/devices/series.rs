//! Writing the library's series to a Kobo. Kobo's own app doesn't read the
//! series inside a sideloaded EPUB, so it has to be put in its database
//! (`.kobo/KoboReader.sqlite`), as calibre's KoboTouch driver does.
//!
//! A book only gets its row there once the Kobo has been unplugged and has
//! imported the file. For books it hasn't seen yet, the series is left in a
//! small table of ours with triggers that fill it in as the row is added (the
//! way kepubify's `seriesmeta` does), so one connection is enough. Both are
//! taken away again the next time there is nothing waiting.
//!
//! Careful by design: only books Magnitide recognises on the device are
//! touched, a book without a series in the library keeps what the Kobo has,
//! only the four series columns change, and the database is backed up first.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use magnitide_catalog::{BookId, Catalog};
use rusqlite::{Connection, OptionalExtension, params};
use unicode_normalization::UnicodeNormalization;

use super::transfer::readable;
use super::{DeviceKind, MatchedBy, Scan};

/// A device path as Kobo's database names it.
const CONTENT_ID: &str = "file:///mnt/onboard/";

/// How many backups are kept.
const BACKUPS: usize = 5;

/// What a sync did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SeriesReport {
    /// Books whose series was changed.
    pub updated: usize,
    /// Books the Kobo hasn't imported yet: filled in when it does.
    pub waiting: usize,
}

/// The series each book on the device should have, by device path.
#[derive(Debug, Default)]
pub struct Plan(BTreeMap<String, (String, f64)>);

impl Plan {
    pub fn new(scan: &Scan, matches: &[Option<(BookId, MatchedBy)>], catalog: &Catalog) -> Self {
        let mut books = BTreeMap::new();
        for (file, m) in scan.files.iter().zip(matches) {
            // Files the Kobo can't read never get a row to wait for.
            if !readable(DeviceKind::Kobo).contains(&file.format.as_str()) {
                continue;
            }
            let Some(book) = m.and_then(|(id, _)| catalog.get(id)) else { continue };
            if let Some(series) = book.series.as_deref().filter(|s| !s.trim().is_empty()) {
                books.insert(content_id(&file.path), (series.to_owned(), book.series_index));
            }
        }
        Self(books)
    }
}

/// macOS may list names decomposed; the Kobo sees them composed.
fn content_id(path: &str) -> String {
    format!("{CONTENT_ID}{}", path.nfc().collect::<String>())
}

/// A row of Kobo's `content`, as far as series go.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    series: Option<String>,
    number: Option<String>,
    id: Option<String>,
    float: Option<f64>,
}

/// Write the plan to the Kobo mounted at `root`. None: it has no database.
pub fn sync(root: &Path, plan: &Plan, backups: &Path) -> Result<Option<SeriesReport>, String> {
    let db = root.join(".kobo/KoboReader.sqlite");
    if !db.is_file() {
        return Ok(None);
    }
    write(&db, plan, backups).map(Some)
}

fn write(db: &Path, plan: &Plan, backups: &Path) -> Result<SeriesReport, String> {
    let text = |e: rusqlite::Error| e.to_string();
    let mut conn = Connection::open(db).map_err(text)?;
    let columns: Vec<String> = conn
        .prepare("PRAGMA table_info(content)")
        .and_then(|mut s| s.query_map([], |r| r.get(1))?.collect())
        .map_err(text)?;
    let needed = ["ContentID", "ContentType", "Series", "SeriesNumber", "SeriesID", "SeriesNumberFloat"];
    if !needed.iter().all(|n| columns.iter().any(|c| c == n)) {
        return Err("its database isn't laid out the way this version expects".into());
    }

    let rows: HashMap<String, Row> = conn
        .prepare(
            "SELECT ContentID, Series, SeriesNumber, SeriesID, SeriesNumberFloat FROM content
             WHERE ContentType = 6 AND ContentID LIKE 'file:///mnt/onboard/%'",
        )
        .and_then(|mut s| {
            s.query_map([], |r| {
                Ok((r.get(0)?, Row { series: r.get(1)?, number: r.get(2)?, id: r.get(3)?, float: r.get(4)? }))
            })?
            .collect()
        })
        .map_err(text)?;
    // A series also bought from Kobo has an id of its own, so its books stay together.
    let bought: HashMap<String, String> = conn
        .prepare(
            "SELECT Series, SeriesID FROM content
             WHERE ContentType = 6 AND ContentID NOT LIKE 'file:%' AND Series <> '' AND SeriesID <> ''",
        )
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(text)?;

    let mut updates = Vec::new();
    let mut waiting = BTreeMap::new();
    for (content, (series, index)) in &plan.0 {
        let want = Row {
            series: Some(series.clone()),
            number: Some(index.to_string()),
            id: Some(bought.get(series).unwrap_or(series).clone()),
            float: Some(*index),
        };
        match rows.get(content) {
            Some(have) if *have == want => {}
            Some(_) => updates.push((content, want)),
            None => {
                waiting.insert(content.clone(), want);
            }
        }
    }

    let has_table = conn
        .query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'magnitide_series'", [], |_| Ok(()))
        .optional()
        .map_err(text)?
        .is_some();
    let already: BTreeMap<String, Row> = if has_table {
        conn.prepare("SELECT ContentID, Series, SeriesNumber, SeriesID, SeriesNumberFloat FROM magnitide_series")
            .and_then(|mut s| {
                s.query_map([], |r| {
                    Ok((r.get(0)?, Row { series: r.get(1)?, number: r.get(2)?, id: r.get(3)?, float: r.get(4)? }))
                })?
                .collect()
            })
            .map_err(text)?
    } else {
        BTreeMap::new()
    };
    let report = SeriesReport { updated: updates.len(), waiting: waiting.len() };
    if updates.is_empty() && waiting == already && has_table != waiting.is_empty() {
        return Ok(report);
    }

    backup(&conn, backups)?;
    let tx = conn.transaction().map_err(text)?;
    // Ours go first, so they don't run on the changes below.
    tx.execute_batch(
        "DROP TRIGGER IF EXISTS magnitide_series_insert;
         DROP TRIGGER IF EXISTS magnitide_series_update;
         DROP TABLE IF EXISTS magnitide_series;",
    )
    .map_err(text)?;
    for (content, row) in updates {
        tx.execute(
            "UPDATE content SET Series = ?2, SeriesNumber = ?3, SeriesID = ?4, SeriesNumberFloat = ?5
             WHERE ContentID = ?1 AND ContentType = 6",
            params![content, row.series, row.number, row.id, row.float],
        )
        .map_err(text)?;
    }
    if !waiting.is_empty() {
        tx.execute_batch(
            "CREATE TABLE magnitide_series (ContentID TEXT NOT NULL PRIMARY KEY, Series TEXT, SeriesNumber TEXT,
                 SeriesID TEXT, SeriesNumberFloat REAL);",
        )
        .map_err(text)?;
        for (content, row) in &waiting {
            tx.execute(
                "INSERT INTO magnitide_series VALUES (?, ?, ?, ?, ?)",
                params![content, row.series, row.number, row.id, row.float],
            )
            .map_err(text)?;
        }
        // On update too: the Kobo may add the row first and fill it in (series and all) after.
        for (name, event) in [("insert", "INSERT"), ("update", "UPDATE OF Series, SeriesNumber, SeriesID")] {
            tx.execute_batch(&format!(
                "CREATE TRIGGER magnitide_series_{name} AFTER {event} ON content
                 WHEN coalesce(new.Series, '') = ''
                      AND EXISTS (SELECT 1 FROM magnitide_series WHERE ContentID = new.ContentID)
                 BEGIN
                     UPDATE content SET
                         Series = (SELECT Series FROM magnitide_series WHERE ContentID = new.ContentID),
                         SeriesNumber = (SELECT SeriesNumber FROM magnitide_series WHERE ContentID = new.ContentID),
                         SeriesID = (SELECT SeriesID FROM magnitide_series WHERE ContentID = new.ContentID),
                         SeriesNumberFloat = (SELECT SeriesNumberFloat FROM magnitide_series WHERE ContentID = new.ContentID)
                     WHERE ContentID = new.ContentID;
                 END;"
            ))
            .map_err(text)?;
        }
    }
    tx.commit().map_err(text)?;
    conn.close().map_err(|(_, e)| e.to_string())?;
    Ok(report)
}

/// A complete copy of the database in `dir` (also of what is only in its
/// write-ahead log), keeping the newest few.
fn backup(conn: &Connection, dir: &Path) -> Result<(), String> {
    const SUFFIX: &str = "-before-series-KoboReader.sqlite";
    let failed = |e: String| format!("couldn't back it up first: {e}");
    fs::create_dir_all(dir).map_err(|e| failed(e.to_string()))?;
    let dest = dir.join(format!("{}{SUFFIX}", Utc::now().format("%Y%m%d-%H%M%S%3f")));
    conn.execute("VACUUM INTO ?", [dest.to_string_lossy()]).map_err(|e| failed(e.to_string()))?;
    let mut old: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| failed(e.to_string()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(SUFFIX)))
        .collect();
    old.sort();
    for p in old.iter().rev().skip(BACKUPS) {
        let _ = fs::remove_file(p);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(books: &[(&str, &str, f64)]) -> Plan {
        Plan(books.iter().map(|(p, s, i)| (content_id(p), ((*s).to_owned(), *i))).collect())
    }

    fn kobo(root: &Path) -> PathBuf {
        fs::create_dir_all(root.join(".kobo")).unwrap();
        let db = root.join(".kobo/KoboReader.sqlite");
        Connection::open(&db)
            .unwrap()
            .execute_batch(
                "CREATE TABLE content (ContentID TEXT NOT NULL, ContentType TEXT NOT NULL, Title TEXT, Series TEXT,
                     SeriesNumber TEXT, SeriesID TEXT, SeriesNumberFloat REAL, ___PercentRead INT, PRIMARY KEY (ContentID));
                 INSERT INTO content VALUES ('file:///mnt/onboard/a.epub', 6, 'A', 'Old', '3', 'Old', 3.0, 40);
                 INSERT INTO content VALUES ('file:///mnt/onboard/b.epub', 6, 'B', NULL, NULL, NULL, 0.0, 0);
                 INSERT INTO content VALUES ('file:///mnt/onboard/mine.epub', 6, 'M', 'Mine', '1', 'Mine', 1.0, 0);
                 INSERT INTO content VALUES ('3b1f', 6, 'S', 'Shop', '1', 'shop-id', 1.0, 0);",
            )
            .unwrap();
        db
    }

    type Stored = (Option<String>, Option<String>, Option<String>, Option<f64>);
    fn stored(db: &Path, path: &str) -> Stored {
        Connection::open(db)
            .unwrap()
            .query_row(
                "SELECT Series, SeriesNumber, SeriesID, SeriesNumberFloat FROM content WHERE ContentID = ?",
                [content_id(path)],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap()
    }
    fn series(name: &str, number: &str, id: &str, float: f64) -> Stored {
        (Some(name.into()), Some(number.into()), Some(id.into()), Some(float))
    }
    fn ours(db: &Path) -> i64 {
        Connection::open(db)
            .unwrap()
            .query_row("SELECT count(*) FROM sqlite_master WHERE name LIKE 'magnitide%'", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn updates_books_the_kobo_has() {
        let tmp = tempfile::tempdir().unwrap();
        let (db, backups) = (kobo(tmp.path()), tmp.path().join("backups"));
        let p = plan(&[("a.epub", "New", 1.5), ("b.epub", "Shop", 2.0)]);
        let report = sync(tmp.path(), &p, &backups).unwrap().unwrap();
        assert_eq!(report, SeriesReport { updated: 2, waiting: 0 });
        assert_eq!(stored(&db, "a.epub"), series("New", "1.5", "New", 1.5));
        assert_eq!(stored(&db, "b.epub"), series("Shop", "2", "shop-id", 2.0), "with the books bought");
        assert_eq!(stored(&db, "mine.epub"), series("Mine", "1", "Mine", 1.0), "not in the plan");
        let read: i64 = Connection::open(&db)
            .unwrap()
            .query_row("SELECT ___PercentRead FROM content WHERE Title = 'A'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(read, 40);
        assert_eq!(ours(&db), 0);
        // Again: nothing to do, so no new backup.
        assert_eq!(sync(tmp.path(), &p, &backups).unwrap().unwrap(), SeriesReport::default());
        assert_eq!(fs::read_dir(&backups).unwrap().count(), 1);
    }

    #[test]
    fn fills_in_books_as_the_kobo_imports_them() {
        let tmp = tempfile::tempdir().unwrap();
        let (db, backups) = (kobo(tmp.path()), tmp.path().join("backups"));
        // Decomposed, as macOS may list it.
        let p = plan(&[("Pr\u{030c}i\u{0301}be\u{030c}h's.epub", "Příběhy", 3.0), ("later.epub", "L", 2.0)]);
        assert_eq!(sync(tmp.path(), &p, &backups).unwrap().unwrap(), SeriesReport { updated: 0, waiting: 2 });
        assert_eq!(ours(&db), 3);
        sync(tmp.path(), &p, &backups).unwrap();
        assert_eq!(fs::read_dir(&backups).unwrap().count(), 1, "the same books still waiting");

        // The Kobo's side, whichever way it adds the row.
        let conn = Connection::open(&db).unwrap();
        conn.execute(
            "INSERT INTO content (ContentID, ContentType) VALUES (?, 6)",
            ["file:///mnt/onboard/Příběh's.epub"],
        )
        .unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO content (ContentID, ContentType, SeriesNumberFloat) VALUES (?, 6, 0)",
            [content_id("later.epub")],
        )
        .unwrap();
        conn.execute(
            "UPDATE content SET Title = 'L', Series = NULL, SeriesID = NULL, SeriesNumberFloat = 0 WHERE ContentID = ?",
            [content_id("later.epub")],
        )
        .unwrap();
        conn.execute("INSERT INTO content (ContentID, ContentType) VALUES ('file:///mnt/onboard/other.epub', 6)", [])
            .unwrap();
        drop(conn);
        assert_eq!(stored(&db, "Příběh's.epub"), series("Příběhy", "3", "Příběhy", 3.0));
        assert_eq!(stored(&db, "later.epub"), series("L", "2", "L", 2.0));
        assert_eq!(stored(&db, "other.epub"), (None, None, None, None));

        // Next time nothing is waiting, so nothing of ours stays behind.
        assert_eq!(sync(tmp.path(), &p, &backups).unwrap().unwrap(), SeriesReport::default());
        assert_eq!(ours(&db), 0);
    }

    #[test]
    fn refuses_an_unexpected_database() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(sync(tmp.path(), &plan(&[]), tmp.path()).unwrap(), None);
        fs::create_dir_all(tmp.path().join(".kobo")).unwrap();
        let db = tmp.path().join(".kobo/KoboReader.sqlite");
        Connection::open(&db).unwrap().execute_batch("CREATE TABLE content (ContentID TEXT);").unwrap();
        assert!(sync(tmp.path(), &plan(&[("a.epub", "A", 1.0)]), tmp.path()).is_err());
    }
}
