//! Where KOReader says a book stands (reading, finished or on hold, and
//! since when), and the passages marked in it.
//!
//! KOReader keeps both with the book's own settings, not in its statistics:
//! a file `metadata.<format>.lua` in a folder named after the book with
//! `.sdr` at its end. The folder is beside the book unless KOReader was told
//! to keep them together in its own (`docsettings`, under the book's path,
//! or `hashdocsettings`, under the book's fingerprint). The file is a Lua
//! table ([`super::lua`]), and what's read of it is its `summary` (the
//! status, and the day it was last changed), its `annotations` (the
//! highlights and notes), the book's fingerprint, its title and its authors.
//!
//! Only a device that's plugged in has these: KOReader syncs its statistics
//! and its positions over Wi-Fi, but not a book's settings.

use std::path::{Path, PathBuf};

use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone};

use super::highlights::NewHighlight;
use super::lua::{self, Value};
use super::{Document, EARLIEST, ReadStatus, Standing};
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

/// What KOReader keeps of one book in the file beside it.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    /// The book, as the file names it: by its fingerprint, title and authors.
    pub document: Document,
    /// Where it stands, if KOReader was told, and for a finished book when.
    pub stands: Option<(ReadStatus, Option<i64>)>,
    /// The passages marked in it, in the file's order.
    pub highlights: Vec<NewHighlight>,
}

impl Kept {
    /// Where the book stands, for [`super::ReadingLog::note`].
    pub fn standing(&self) -> Option<Standing> {
        let (status, finished) = self.stands?;
        Some(Standing {
            fingerprint: self.document.fingerprint.clone(),
            title: self.document.title.clone(),
            status,
            finished,
        })
    }
}

/// What KOReader keeps of the books on the device mounted at `root`: every
/// one it says where it stands of, or has highlights in.
pub fn on_device(root: &Path) -> Vec<Kept> {
    files_on(root).iter().filter_map(|file| read(file)).collect()
}

/// What the settings in `file` say of their book, if anything of this.
pub fn read(file: &Path) -> Option<Kept> {
    if std::fs::metadata(file).ok()?.len() > BIGGEST {
        return None;
    }
    let table = lua::parse(&std::fs::read(file).ok()?)?;
    let stands = stands(&table);
    let highlights = highlights(&table);
    if stands.is_none() && highlights.is_empty() {
        return None;
    }
    let of = |of: &str, name: &str| table.get(of).and_then(|t| text(t, name));
    let title = of("doc_props", "title").or_else(|| of("stats", "title")).unwrap_or_default().to_owned();
    // Several authors are one to a line.
    let authors = of("doc_props", "authors")
        .or_else(|| of("stats", "authors"))
        .map(|a| a.lines().map(|a| a.trim().to_owned()).filter(|a| !a.is_empty()).collect())
        .unwrap_or_default();
    let fingerprint = table
        .get("partial_md5_checksum")
        .and_then(Value::as_str)
        .map(|f| f.trim().to_ascii_lowercase())
        .filter(|f| is_fingerprint(f))
        .or_else(|| fingerprint_beside(file));
    if fingerprint.is_none() && title.is_empty() {
        return None;
    }
    Some(Kept { document: Document::named(fingerprint, title, authors), stands, highlights })
}

/// The words called `name` in a table, if it has any.
fn text<'a>(table: &'a Value, name: &str) -> Option<&'a str> {
    table.get(name).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

/// Where the book stands, and for a finished one when, if its settings say.
fn stands(table: &Value) -> Option<(ReadStatus, Option<i64>)> {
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
    let finished = text(summary, "modified")
        .filter(|_| status == ReadStatus::Finished)
        .and_then(|day| NaiveDate::parse_from_str(day, "%Y-%m-%d").ok())
        .and_then(|day| day.and_hms_opt(12, 0, 0))
        .and_then(here)
        .filter(|&at| at >= EARLIEST);
    Some((status, finished))
}

/// A time on the device's clock (which says nothing of where it is, so
/// taken to be here), in seconds since the epoch.
fn here(time: NaiveDateTime) -> Option<i64> {
    Local.from_local_datetime(&time).earliest().map(|at| at.timestamp())
}

/// The passages marked in a book, from its settings.
///
/// KOReader lists them as `annotations`: each with the passage (`text`),
/// what was written about it (`note`), its chapter, its page out of the
/// book's (`pageno` of `doc_pages`), and when it was made and changed, on
/// the device's clock. A page that was only bookmarked is in the list too,
/// and has no passage: nothing from one place (`pos0`) to another. It gives
/// them no names, so when one was made stands for one.
///
/// Before 2024 they were among its `bookmarks`, the `highlighted` ones,
/// where the passage is `notes` and `text` is what the bookmark is called:
/// the note written on it, or a name KOReader made up with the time in it.
/// A book not opened since still has them so.
fn highlights(table: &Value) -> Vec<NewHighlight> {
    let pages = table.get("doc_pages").and_then(Value::as_number).filter(|&p| p >= 1.0);
    let through = |page: Option<&Value>| {
        let page = page.and_then(Value::as_number)?;
        Some((page / pages?).clamp(0.0, 1.0))
    };
    let when = |of: &Value, name: &str| {
        let time = NaiveDateTime::parse_from_str(text(of, name)?, "%Y-%m-%d %H:%M:%S").ok()?;
        here(time).filter(|&at| at >= EARLIEST)
    };
    let mut out: Vec<NewHighlight> = Vec::new();
    let mut add = |made_at: &str, of: &Value, passage: Option<&str>, note: Option<&str>, page: Option<&Value>| {
        if passage.is_none() && note.is_none() {
            return;
        }
        // Two made in the same second are still two.
        let same = out.iter().filter(|h| h.id.split('#').next() == Some(made_at)).count();
        let made = when(of, "datetime");
        out.push(NewHighlight {
            id: if same == 0 { made_at.to_owned() } else { format!("{made_at}#{same}") },
            text: passage.unwrap_or_default().to_owned(),
            note: note.map(str::to_owned),
            chapter: text(of, "chapter").map(str::to_owned),
            position: through(page),
            made,
            changed: when(of, "datetime_updated").filter(|&at| Some(at) != made),
        });
    };
    if let Some(annotations) = table.get("annotations") {
        for a in annotations.items() {
            let Some(made_at) = text(a, "datetime") else { continue };
            if a.get("pos0").is_none() && a.get("drawer").is_none() {
                continue;
            }
            add(made_at, a, text(a, "text"), text(a, "note"), a.get("pageno"));
        }
    } else if let Some(bookmarks) = table.get("bookmarks") {
        for b in bookmarks.items() {
            let Some(made_at) = text(b, "datetime") else { continue };
            if b.get("highlighted") != Some(&Value::Bool(true)) {
                continue;
            }
            let passage = text(b, "notes");
            let note = text(b, "text").filter(|t| !t.contains(made_at) && Some(*t) != passage);
            // A page's number in a book with fixed pages; elsewhere, a place in its text.
            add(made_at, b, passage, note, b.get("page"));
        }
    }
    out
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
            read(&file).and_then(|kept| kept.standing()),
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
            assert_eq!(read(&file).unwrap().stands, Some((ours, None)));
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
        assert_eq!(read(&file).unwrap().document.fingerprint, Some(partial_md5(&book).unwrap()));

        // Filed by fingerprint, the folder says.
        let filed = tmp.path().join(format!("hashdocsettings/01/{DUNE}.sdr/metadata.epub.lua"));
        write(&filed, &settings(None, "Dune", "complete", "2026-12-20"));
        assert_eq!(read(&filed).unwrap().document.fingerprint.as_deref(), Some(DUNE));

        // Neither: its title is what there is.
        std::fs::remove_file(&book).unwrap();
        let book = read(&file).unwrap().document;
        assert_eq!(
            (book.fingerprint, book.title.as_str(), book.authors),
            (None, "Dune", vec!["Frank Herbert".to_owned()])
        );
    }

    /// A time on this computer's clock, as seconds since the epoch.
    fn at(day: u32, hour: u32, minute: u32) -> Option<i64> {
        Some(Local.with_ymd_and_hms(2026, 12, day, hour, minute, 0).unwrap().timestamp())
    }

    #[test]
    fn a_books_highlights_and_notes_are_read_from_its_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("Dune.sdr/metadata.epub.lua");
        // A highlight with a note, a page only bookmarked, a highlight, two made
        // in the same second, a note on no words, and one with nothing to it.
        write(
            &file,
            r#"return {
    ["annotations"] = {
        [1] = {
            ["chapter"] = "Book One: Dune",
            ["color"] = "yellow",
            ["datetime"] = "2026-12-20 21:03:00",
            ["datetime_updated"] = "2026-12-21 08:00:00",
            ["drawer"] = "lighten",
            ["note"] = "the litany",
            ["page"] = "/body/DocFragment[5]/body/p[3]/text().0",
            ["pageno"] = 153,
            ["pos0"] = "/body/DocFragment[5]/body/p[3]/text().0",
            ["pos1"] = "/body/DocFragment[5]/body/p[3]/text().24",
            ["text"] = "Fear is the mind-killer.",
        },
        [2] = {
            ["chapter"] = "Book One: Dune",
            ["datetime"] = "2026-12-20 21:10:00",
            ["page"] = "/body/DocFragment[5]/body/p[9]/text().0",
            ["pageno"] = 160,
            ["text"] = "in Book One: Dune",
        },
        [3] = {
            ["chapter"] = "Book Two: Muad'Dib",
            ["datetime"] = "2026-12-22 07:30:00",
            ["drawer"] = "underscore",
            ["pageno"] = 459,
            ["pos0"] = {
                ["page"] = 459,
                ["x"] = 10.5,
                ["y"] = 20,
            },
            ["pos1"] = {
                ["page"] = 459,
                ["x"] = 90,
                ["y"] = 24,
            },
            ["text"] = "The spice\nmust flow.",
        },
        [4] = {
            ["datetime"] = "2026-12-22 07:30:00",
            ["drawer"] = "lighten",
            ["pageno"] = 9000,
            ["pos0"] = "a",
            ["pos1"] = "b",
            ["text"] = "the same second",
        },
        [5] = {
            ["datetime"] = "2026-12-22 07:31:00",
            ["drawer"] = "lighten",
            ["note"] = "a note on a picture",
            ["pos0"] = "a",
            ["pos1"] = "b",
        },
        [6] = {
            ["datetime"] = "2026-12-22 07:32:00",
            ["drawer"] = "lighten",
            ["pos0"] = "a",
            ["pos1"] = "b",
            ["text"] = "  ",
        },
    },
    ["doc_pages"] = 612,
    ["doc_props"] = {
        ["authors"] = "Frank Herbert\nBrian Herbert",
        ["title"] = "Dune",
    },
    ["partial_md5_checksum"] = "0123456789abcdef0123456789abcdef",
}
"#,
        );
        let kept = read(&file).unwrap();
        // Nothing said of where it stands: it's read for its highlights alone.
        assert_eq!((kept.stands, kept.standing()), (None, None));
        assert_eq!(
            kept.document,
            Document::named(Some(DUNE.into()), "Dune".into(), vec!["Frank Herbert".into(), "Brian Herbert".into()])
        );
        let marked = |id: &str, text: &str, chapter: Option<&str>, position, made| NewHighlight {
            id: id.into(),
            text: text.into(),
            note: None,
            chapter: chapter.map(str::to_owned),
            position,
            made,
            changed: None,
        };
        assert_eq!(
            kept.highlights,
            [
                NewHighlight {
                    note: Some("the litany".into()),
                    changed: at(21, 8, 0),
                    ..marked(
                        "2026-12-20 21:03:00",
                        "Fear is the mind-killer.",
                        Some("Book One: Dune"),
                        Some(0.25),
                        at(20, 21, 3)
                    )
                },
                marked(
                    "2026-12-22 07:30:00",
                    "The spice\nmust flow.",
                    Some("Book Two: Muad'Dib"),
                    Some(0.75),
                    at(22, 7, 30)
                ),
                // A page past the book's end is at its end.
                marked("2026-12-22 07:30:00#1", "the same second", None, Some(1.0), at(22, 7, 30)),
                NewHighlight {
                    note: Some("a note on a picture".into()),
                    ..marked("2026-12-22 07:31:00", "", None, None, at(22, 7, 31))
                },
            ]
        );
    }

    #[test]
    fn highlights_kept_the_way_koreader_used_to_are_read_too() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("Dune.sdr/metadata.epub.lua");
        // The first has the name KOReader gave it; the second, a note written
        // in its place; the third is a page bookmarked.
        write(
            &file,
            r#"return {
    ["bookmarks"] = {
        [1] = {
            ["chapter"] = "Book One: Dune",
            ["datetime"] = "2023-12-20 21:03:00",
            ["highlighted"] = true,
            ["notes"] = "Fear is the mind-killer.",
            ["page"] = "/body/DocFragment[5]/body/p[3]/text().0",
            ["pos0"] = "/body/DocFragment[5]/body/p[3]/text().0",
            ["pos1"] = "/body/DocFragment[5]/body/p[3]/text().24",
            ["text"] = "Page 153 Fear is the mind-killer. @ 2023-12-20 21:03:00",
        },
        [2] = {
            ["datetime"] = "2023-12-21 09:00:00",
            ["highlighted"] = true,
            ["notes"] = "The spice must flow.",
            ["page"] = 306,
            ["text"] = "said twice",
        },
        [3] = {
            ["datetime"] = "2023-12-21 09:05:00",
            ["notes"] = "in Book One: Dune",
            ["page"] = 310,
        },
    },
    ["doc_pages"] = 612,
    ["doc_props"] = {
        ["title"] = "Dune",
    },
    ["highlight"] = {
        [153] = {
            [1] = {
                ["datetime"] = "2023-12-20 21:03:00",
                ["text"] = "Fear is the mind-killer.",
            },
        },
    },
    ["summary"] = {
        ["modified"] = "2023-12-25",
        ["status"] = "complete",
    },
}
"#,
        );
        let kept = read(&file).unwrap();
        assert_eq!(kept.stands.map(|(status, _)| status), Some(ReadStatus::Finished));
        let told: Vec<_> = kept
            .highlights
            .iter()
            .map(|h| (h.text.as_str(), h.note.as_deref(), h.chapter.as_deref(), h.position))
            .collect();
        assert_eq!(
            told,
            [
                ("Fear is the mind-killer.", None, Some("Book One: Dune"), None),
                ("The spice must flow.", Some("said twice"), None, Some(0.5)),
            ]
        );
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

        let mut found: Vec<(String, ReadStatus)> =
            on_device(root).iter().filter_map(Kept::standing).map(|s| (s.title, s.status)).collect();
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
