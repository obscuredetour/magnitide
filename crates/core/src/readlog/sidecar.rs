//! Where KOReader says a book stands: reading, finished or on hold, and
//! since when.
//!
//! KOReader keeps that with the book's own settings, not in its statistics:
//! a file `metadata.<format>.lua` in a folder named after the book with
//! `.sdr` at its end. The folder is beside the book unless KOReader was told
//! to keep them together in its own (`docsettings`, under the book's path,
//! or `hashdocsettings`, under the book's fingerprint). The file is a Lua
//! table ([`super::lua`]), and what's read of it is its `summary` (the
//! status, and the day it was last changed), the book's fingerprint and its
//! title.
//!
//! Only a device that's plugged in has these: KOReader syncs its statistics
//! and its positions over Wi-Fi, but not a book's settings.

use std::path::{Path, PathBuf};

use chrono::{Local, NaiveDate, TimeZone};

use super::lua::{self, Value};
use super::{EARLIEST, ReadStatus, Standing};
use crate::fingerprint::partial_md5;

/// Where KOReader is installed on the devices it runs on, relative to the
/// device's root (as [`super::koreader`] finds its statistics).
const HOMES: &[&str] = &[".adds/koreader", "koreader", "applications/koreader", ".kobo/koreader"];

/// The folders of its own it keeps books' settings in, when told to.
const KEPT_IN: &[&str] = &["docsettings", "hashdocsettings"];

/// Folders inside folders, at most, in the search for books.
const DEEPEST: usize = 8;

/// The biggest file read (bytes): a book's settings hold its highlights
/// too, but not this many.
const BIGGEST: u64 = 16 * 1024 * 1024;

/// Where the books on the device mounted at `root` stand, for every one
/// KOReader has said so of.
pub fn on_device(root: &Path) -> Vec<Standing> {
    files_on(root).iter().filter_map(|file| read(file)).collect()
}

/// Where the book whose settings are in `file` stands, if it says.
pub fn read(file: &Path) -> Option<Standing> {
    if std::fs::metadata(file).ok()?.len() > BIGGEST {
        return None;
    }
    let table = lua::parse(&std::fs::read(file).ok()?)?;
    let summary = table.get("summary")?;
    let status = match summary.get("status").and_then(Value::as_str)? {
        "reading" => ReadStatus::Reading,
        "complete" => ReadStatus::Finished,
        // KOReader's name for "On hold".
        "abandoned" => ReadStatus::OnHold,
        _ => return None,
    };
    // The day the status was last set, which for a finished book is the
    // day it was finished: a day without a time, taken as its middle.
    let finished = summary
        .get("modified")
        .and_then(Value::as_str)
        .filter(|_| status == ReadStatus::Finished)
        .and_then(|day| NaiveDate::parse_from_str(day.trim(), "%Y-%m-%d").ok())
        .and_then(|day| day.and_hms_opt(12, 0, 0))
        .and_then(|noon| Local.from_local_datetime(&noon).earliest())
        .map(|at| at.timestamp())
        .filter(|&at| at >= EARLIEST);
    let text = |of: &str, name: &str| {
        table.get(of).and_then(|t| t.get(name)).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    };
    let title = text("doc_props", "title").or_else(|| text("stats", "title")).unwrap_or_default().to_owned();
    let fingerprint = table
        .get("partial_md5_checksum")
        .and_then(Value::as_str)
        .map(|f| f.trim().to_ascii_lowercase())
        .filter(|f| is_fingerprint(f))
        .or_else(|| fingerprint_beside(file));
    if fingerprint.is_none() && title.is_empty() {
        return None;
    }
    Some(Standing { fingerprint, title, status, finished })
}

fn is_fingerprint(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The fingerprint of the book a settings file is for, when the file
/// itself doesn't say: the folder's name where KOReader files them by
/// fingerprint, or else that of the book beside the folder.
fn fingerprint_beside(file: &Path) -> Option<String> {
    let folder = file.parent()?;
    let stem = folder.file_name()?.to_str()?.strip_suffix(".sdr")?;
    if is_fingerprint(stem) {
        return Some(stem.to_ascii_lowercase());
    }
    // "metadata.epub.lua", in "Dune.sdr" beside "Dune.epub".
    let format = file.file_name()?.to_str()?.strip_prefix("metadata.")?.strip_suffix(".lua")?;
    partial_md5(&folder.with_file_name(format!("{stem}.{format}"))).ok()
}

/// Every book's settings file KOReader keeps on the device at `root`.
fn files_on(root: &Path) -> Vec<PathBuf> {
    // Beside the books, wherever those are; and in KOReader's own folders.
    let mut folders = vec![(root.to_path_buf(), 0)];
    for home in HOMES {
        folders.extend(KEPT_IN.iter().map(|kept| (root.join(home).join(kept), 0)));
    }
    let mut files = Vec::new();
    while let Some((folder, depth)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            // Hidden folders hold no books, and KOReader's own (its
            // program: thousands of files) is looked into above.
            if name.starts_with('.') || name == "koreader" || !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            if name.ends_with(".sdr") {
                files.extend(settings_in(&entry.path()));
            } else if depth < DEEPEST {
                folders.push((entry.path(), depth + 1));
            }
        }
    }
    files.sort();
    files
}

/// The settings files in a book's `.sdr` folder: one for each format of
/// the book that was opened (not the copies KOReader keeps of the last).
fn settings_in(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("metadata.") && n.ends_with(".lua"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A book's settings as KOReader writes them.
    fn settings(checksum: Option<&str>, title: &str, status: &str, modified: &str) -> String {
        let checksum = checksum.map(|c| format!("    [\"partial_md5_checksum\"] = \"{c}\",\n")).unwrap_or_default();
        format!(
            "-- we can read Lua syntax here!\nreturn {{\n    [\"doc_pages\"] = 612,\n    [\"doc_props\"] = {{\n        \
             [\"authors\"] = \"Frank Herbert\",\n        [\"title\"] = \"{title}\",\n    }},\n{checksum}    \
             [\"percent_finished\"] = 1,\n    [\"summary\"] = {{\n        [\"modified\"] = \"{modified}\",\n        \
             [\"status\"] = \"{status}\",\n    }},\n}}\n"
        )
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// Noon on a day here, as seconds since the epoch.
    fn noon(year: i32, month: u32, day: u32) -> i64 {
        Local.with_ymd_and_hms(year, month, day, 12, 0, 0).unwrap().timestamp()
    }

    const DUNE: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn a_finished_book_says_so_and_when() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("Dune.sdr/metadata.epub.lua");
        write(&file, &settings(Some(DUNE), "Dune", "complete", "2026-12-20"));
        assert_eq!(
            read(&file),
            Some(Standing {
                fingerprint: Some(DUNE.into()),
                title: "Dune".into(),
                status: ReadStatus::Finished,
                finished: Some(noon(2026, 12, 20)),
            })
        );
    }

    #[test]
    fn a_book_being_read_or_on_hold_has_no_day_it_was_finished() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("Dune.sdr/metadata.epub.lua");
        for (theirs, ours) in [("reading", ReadStatus::Reading), ("abandoned", ReadStatus::OnHold)] {
            write(&file, &settings(Some(DUNE), "Dune", theirs, "2026-12-20"));
            let standing = read(&file).unwrap();
            assert_eq!((standing.status, standing.finished), (ours, None));
        }
        // A status this doesn't know, and a book KOReader was never told anything of.
        write(&file, &settings(Some(DUNE), "Dune", "shelved", "2026-12-20"));
        assert_eq!(read(&file), None);
        write(&file, "return {\n    [\"doc_pages\"] = 612,\n}\n");
        assert_eq!(read(&file), None);
        write(&file, "not Lua at all");
        assert_eq!(read(&file), None);
    }

    #[test]
    fn a_file_that_doesnt_name_its_book_is_for_the_one_beside_it() {
        let tmp = tempfile::tempdir().unwrap();
        let book = tmp.path().join("Herbert/Dune.epub");
        write(&book, "the book itself");
        let file = tmp.path().join("Herbert/Dune.sdr/metadata.epub.lua");
        write(&file, &settings(None, "Dune", "complete", "2026-12-20"));
        assert_eq!(read(&file).unwrap().fingerprint, Some(partial_md5(&book).unwrap()));

        // Filed by fingerprint, the folder says.
        let filed = tmp.path().join(format!("hashdocsettings/01/{DUNE}.sdr/metadata.epub.lua"));
        write(&filed, &settings(None, "Dune", "complete", "2026-12-20"));
        assert_eq!(read(&filed).unwrap().fingerprint.as_deref(), Some(DUNE));

        // Neither: its title is what there is.
        std::fs::remove_file(&book).unwrap();
        let standing = read(&file).unwrap();
        assert_eq!((standing.fingerprint, standing.title.as_str()), (None, "Dune"));
    }

    #[test]
    fn a_devices_books_are_found_wherever_koreader_keeps_their_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let other = "fedcba9876543210fedcba9876543210";
        let third = "00112233445566778899aabbccddeeff";
        // Beside the book, in KOReader's folder under the book's path, and under its fingerprint.
        write(
            &root.join("Herbert/Dune.sdr/metadata.epub.lua"),
            &settings(Some(DUNE), "Dune", "complete", "2026-12-20"),
        );
        write(
            &root.join(".adds/koreader/docsettings/mnt/onboard/Emma.sdr/metadata.epub.lua"),
            &settings(Some(other), "Emma", "reading", "2026-12-21"),
        );
        write(
            &root.join(format!("koreader/hashdocsettings/00/{third}.sdr/metadata.pdf.lua")),
            &settings(None, "Ulysses", "abandoned", "2026-12-22"),
        );
        // Not settings: the copy KOReader keeps of the last, a Kindle's own
        // folder of the same kind, and whatever is in hidden folders.
        write(
            &root.join("Herbert/Dune.sdr/metadata.epub.lua.old"),
            &settings(Some(DUNE), "Dune", "reading", "2026-12-01"),
        );
        write(&root.join("documents/Emma.sdr/Emma.azw3f"), "a Kindle's");
        write(&root.join(".Trashes/Old.sdr/metadata.epub.lua"), &settings(Some(DUNE), "Old", "complete", "2026-01-01"));

        let mut found: Vec<(String, ReadStatus)> = on_device(root).into_iter().map(|s| (s.title, s.status)).collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            found,
            [
                ("Dune".to_owned(), ReadStatus::Finished),
                ("Emma".to_owned(), ReadStatus::Reading),
                ("Ulysses".to_owned(), ReadStatus::OnHold),
            ]
        );
    }
}
