//! A library action for the tests: tags the selected books as read, counts
//! the words in their TXT files into a description, brings in books from a
//! folder the user gives it, and misbehaves on request.

use magnitide_plugin_sdk::prelude::*;

struct Actions;

impl LibraryAction for Actions {
    fn menu() -> Vec<MenuItem> {
        vec![
            MenuItem { id: "read".into(), text: "Mark as Read".into(), needs_selection: true },
            MenuItem { id: "count".into(), text: "Count Words".into(), needs_selection: true },
            MenuItem { id: "survey".into(), text: "Survey the Library".into(), needs_selection: false },
            MenuItem { id: "ask".into(), text: "Ask First".into(), needs_selection: false },
            MenuItem { id: "name".into(), text: "Ask a Name".into(), needs_selection: false },
            MenuItem { id: "bring".into(), text: "Bring In Books".into(), needs_selection: false },
            MenuItem { id: "probe".into(), text: "Read a File".into(), needs_selection: false },
            MenuItem { id: "forget".into(), text: "Forget the Folder".into(), needs_selection: false },
            MenuItem { id: "signin".into(), text: "Sign In".into(), needs_selection: false },
            MenuItem { id: "whoami".into(), text: "Signed In?".into(), needs_selection: false },
            MenuItem { id: "signout".into(), text: "Sign Out".into(), needs_selection: false },
            MenuItem { id: "reading".into(), text: "Sum Up Reading".into(), needs_selection: false },
            MenuItem { id: "fail".into(), text: "Fail".into(), needs_selection: false },
            MenuItem { id: "loop".into(), text: "Loop".into(), needs_selection: false },
        ]
    }

    fn run(item: String, selection: Vec<u64>) -> Result<String, String> {
        log::info(format!("run {item} on {selection:?}"));
        match item.as_str() {
            "read" => {
                let books = library::books(&selection);
                let total = books.len() as u32;
                for (i, b) in books.iter().enumerate() {
                    ui::status(&format!("Marking {}…", b.title));
                    ui::progress(i as u32, total);
                    let mut tags = b.tags.clone();
                    if !tags.iter().any(|t| t == "Read") {
                        tags.push("Read".into());
                    }
                    let fields = library::fields();
                    let custom = if fields.iter().any(|f| f.key == "read") {
                        vec![CustomEdit { key: "read".into(), value: Some(FieldValue::Boolean(true)) }]
                    } else {
                        vec![]
                    };
                    library::edit(
                        b.id,
                        &BookEdit {
                            title: None,
                            authors: None,
                            series: None,
                            publisher: None,
                            published: None,
                            rating: None,
                            tags: Some(tags),
                            languages: None,
                            identifiers: None,
                            description_html: None,
                            custom,
                        },
                    )?;
                }
                Ok(format!("Marked {} as read", plural(total)))
            }
            "count" => {
                let mut counted = 0;
                for b in library::books(&selection) {
                    if !b.formats.iter().any(|f| f == "TXT") {
                        continue;
                    }
                    let path = library::open_format(b.id, "TXT")?;
                    let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
                    let words = text.split_whitespace().count();
                    library::edit(b.id, &BookEdit { description_html: Some(format!("<p>{words} words</p>")), ..unchanged() })?;
                    // A fresh copy of the text, upper-cased, as a new format.
                    std::fs::write("/out/shout.txt", text.to_uppercase()).map_err(|e| e.to_string())?;
                    library::add_format(b.id, "SHOUT", "/out/shout.txt")?;
                    counted += 1;
                }
                Ok(format!("Counted words in {}", plural(counted)))
            }
            "survey" => {
                let all = library::all_books();
                let unread = library::search("tag:unread");
                Ok(format!("{} books, {} unread", all.len(), unread.len()))
            }
            "ask" => match ui::ask(&format!("Tag {} as read?", plural(selection.len() as u32)), &["Tag".into(), "Skip".into()]) {
                Some(0) => Ok("Tagged".into()),
                Some(_) => Ok("Skipped".into()),
                None => Ok("No answer".into()),
            },
            "name" => Ok(match ui::ask_text("What's your name?", "Your name") {
                Some(name) => format!("Hello, {name}"),
                None => "Hello, stranger".into(),
            }),
            // Text files in a folder the user gives, picked from a list, added as books.
            "bring" => {
                // The folder from last time, while it's still the plugin's to read.
                let folder = match settings::get("folder").filter(|f| files::folders().contains(f)) {
                    Some(folder) => folder,
                    None => {
                        let folder = files::pick_folder("Where the books to bring in are").ok_or("No folder was chosen.")?;
                        settings::set("folder", &folder)?;
                        folder
                    }
                };
                let texts: Vec<files::Entry> =
                    files::list_folder(&folder)?.into_iter().filter(|e| !e.is_folder && e.name.ends_with(".txt")).collect();
                let items: Vec<SelectItem> = texts
                    .iter()
                    .map(|e| {
                        let mut item = ui::item(title_of(&e.name));
                        item.subtitle = e.name.clone();
                        item.note = format!("{} bytes", e.size);
                        item.selected = true;
                        if library::find(&title_of(&e.name), None).is_some() {
                            item.disabled_reason = Some("Already in the library".into());
                        }
                        item
                    })
                    .collect();
                let picked = ui::select("Which books?", &items, true).ok_or("Nothing was picked.")?;
                let mut added = 0;
                for i in picked {
                    let name = &texts[i as usize].name;
                    let path = format!("{folder}/{name}");
                    // Both ways of reading give the same file.
                    let text = std::fs::read_to_string(files::open(&path)?).map_err(|e| format!("{name}: {e}"))?;
                    if files::read_all(&path)? != text.as_bytes() {
                        return Err(format!("{name} read differently in pieces"));
                    }
                    let out = format!("/out/{name}");
                    std::fs::write(&out, &text).map_err(|e| e.to_string())?;
                    let meta = BookMetadata {
                        title: Some(title_of(name)),
                        authors: vec![],
                        series: None,
                        series_index: None,
                        publisher: None,
                        published: None,
                        languages: vec![],
                        identifiers: vec![],
                        description: None,
                        tags: vec!["Brought in".into()],
                        cover: None,
                        uuids: vec![],
                    };
                    if library::add_book(&[out], Some(&meta), IfExists::Join)?.outcome == AddOutcome::Added {
                        added += 1;
                    }
                }
                Ok(format!("Added {}", plural(added)))
            }
            // Read the file the `probe` setting names: allowed only in a folder given.
            "probe" => {
                let path = settings::get("probe").ok_or("No file to read.")?;
                let bytes = files::read(&path, 0, 5)?;
                Ok(String::from_utf8_lossy(&bytes).into_owned())
            }
            "forget" => {
                settings::remove("folder");
                Ok(format!("Remembering: {}", settings::keys().join(", ")))
            }
            // A token asked for once, kept in the keychain.
            "signin" => {
                let token = ui::ask_secret("Your token?", "token").ok_or("No token was given.")?;
                secrets::set("token", &token)?;
                Ok("Signed in".into())
            }
            "whoami" => Ok(match secrets::get("token")? {
                Some(token) => format!("Signed in, with a token of {} characters", token.len()),
                None => "Signed out".into(),
            }),
            "signout" => {
                secrets::remove("token")?;
                Ok("Signed out".into())
            }
            // The reading since the last run, by book; the time of the run is remembered.
            "reading" => {
                let since = settings::get("read-until").and_then(|t| t.parse::<i64>().ok());
                let sessions = reading::sessions(None, since)?;
                let mut lines = Vec::new();
                for book in reading::books()? {
                    let own: Vec<&reading::Session> = sessions.iter().filter(|s| s.document == book.document).collect();
                    if own.is_empty() {
                        continue;
                    }
                    let minutes: u32 = own.iter().map(|s| s.active_secs).sum::<u32>() / 60;
                    let reached = own.iter().filter_map(|s| s.end_progress).fold(0.0, f64::max);
                    let days: std::collections::BTreeSet<i64> =
                        own.iter().map(|s| reading::local_day(s.started, 4 * 3600)).collect();
                    lines.push(format!(
                        "{}{}: {minutes} min over {} on {}, to {:.0}%",
                        book.title,
                        if book.book.is_some() { "" } else { " (not in the library)" },
                        if own.len() == 1 { "1 sitting".into() } else { format!("{} sittings", own.len()) },
                        if days.len() == 1 { "1 day".into() } else { format!("{} days", days.len()) },
                        reached * 100.0
                    ));
                }
                if let Some(last) = sessions.iter().map(|s| s.ended).max() {
                    settings::set("read-until", &(last + 1).to_string())?;
                }
                Ok(if lines.is_empty() { "Nothing new".into() } else { lines.join("; ") })
            }
            "fail" => Err("This action failed on purpose.".into()),
            "loop" => loop {
                std::hint::black_box(0);
            },
            other => Err(format!("unknown item {other}")),
        }
    }
}

fn unchanged() -> BookEdit {
    BookEdit {
        title: None,
        authors: None,
        series: None,
        publisher: None,
        published: None,
        rating: None,
        tags: None,
        languages: None,
        identifiers: None,
        description_html: None,
        custom: vec![],
    }
}

/// "dune.txt" → "dune".
fn title_of(name: &str) -> String {
    name.trim_end_matches(".txt").to_owned()
}

fn plural(n: u32) -> String {
    if n == 1 { "1 book".into() } else { format!("{n} books") }
}

magnitide_plugin_sdk::export_library_action!(Actions);
