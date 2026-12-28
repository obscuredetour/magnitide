//! How far through a book a reading position is, for readers that note
//! where a sitting ended as a place in the book's file and not as a
//! percent (Kobalt, as KOReader does: an XPointer such as
//! `/body[1]/DocFragment[13]/body[1]/div[1]/p[92]/span[2]/text()[1].0`,
//! the 13th file of the EPUB's reading order and a path of elements in it).
//!
//! The fraction is of the book's text: the letters before the position
//! over all of them, white space aside. A reader counts by its own pages,
//! so it can differ by a percent or so; on a real book the two agreed to
//! the percent.

use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

use crate::metadata::epub::{MAX_XML, Res, Zip, opf_path, parse_xml, read_entry, resolve};

/// A file of the book larger than this isn't read.
const MAX_FILE: u64 = 16 << 20;
/// A reading order longer than this isn't a book.
const MAX_FILES: usize = 5_000;

/// An EPUB's text, measured: enough to say how far through a position is.
pub(crate) struct BookText {
    zip: Zip,
    /// The files of the reading order, as the zip names them, and how much text each has.
    files: Vec<(String, u64)>,
    total: u64,
}

impl BookText {
    /// Measure the EPUB at `path`. None for anything else, or a book with no text.
    pub(crate) fn open(path: &Path) -> Option<Self> {
        Self::measure(path).ok().filter(|b| b.total > 0)
    }

    fn measure(path: &Path) -> Res<Self> {
        let mut zip = ZipArchive::new(BufReader::new(File::open(path)?))?;
        let opf_path = opf_path(&mut zip)?;
        let opf = String::from_utf8(read_entry(&mut zip, &opf_path, MAX_XML)?)?;
        let opf = parse_xml(&opf)?;
        let items: HashMap<&str, &str> = opf
            .descendants()
            .filter(|n| n.tag_name().name() == "item")
            .filter_map(|n| Some((n.attribute("id")?, n.attribute("href")?)))
            .collect();
        let names: Vec<String> = opf
            .descendants()
            .filter(|n| n.tag_name().name() == "itemref")
            .filter_map(|n| items.get(n.attribute("idref")?))
            .map(|href| resolve(&opf_path, href))
            .take(MAX_FILES)
            .collect();
        let mut files = Vec::with_capacity(names.len());
        for name in names {
            // One that can't be read has no text, but keeps its place in the order.
            let chars = read_entry(&mut zip, &name, MAX_FILE).map_or(0, |bytes| walk(&bytes, &[]).0);
            files.push((name, chars));
        }
        let total = files.iter().map(|f| f.1).sum();
        Ok(Self { zip, files, total })
    }

    /// How far through the book `position` is, 0–1. None when it isn't a
    /// place in one of the book's files.
    pub(crate) fn progress(&mut self, position: &str) -> Option<f64> {
        let (file, steps) = parse(position)?;
        let (name, _) = self.files.get(file)?;
        let before: u64 = self.files[..file].iter().map(|f| f.1).sum();
        // A path that leads nowhere in the file (it was changed since) is the file's start.
        let inside =
            read_entry(&mut self.zip, name, MAX_FILE).ok().and_then(|bytes| walk(&bytes, &steps).1).unwrap_or(0);
        Some(((before + inside) as f64 / self.total as f64).clamp(0.0, 1.0))
    }
}

/// A position's file (its place in the reading order, from 0) and the
/// elements that lead to it in that file: each a name and which of its
/// parent's children of that name it is, from 1. The text node and the
/// offset at the end are left: the element is close enough.
fn parse(position: &str) -> Option<(usize, Vec<(String, usize)>)> {
    let rest =
        position.strip_prefix("/body[1]/DocFragment[").or_else(|| position.strip_prefix("/body/DocFragment["))?;
    let (file, path) = rest.split_once(']')?;
    let file = file.parse::<usize>().ok()?.checked_sub(1)?;
    let mut steps = Vec::new();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        let (name, index) = match part.split_once('[') {
            Some((name, index)) => (name, index.strip_suffix(']').and_then(|i| i.parse().ok())),
            None => (part, Some(1)),
        };
        let (Some(index), true) = (index, !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric())) else {
            break;
        };
        steps.push((name.to_ascii_lowercase(), index));
    }
    Some((file, steps))
}

/// How much text a file's body has, and how much of it comes before the
/// element `steps` lead to (the deepest of them that's there; none when
/// not even the first is).
fn walk(xhtml: &[u8], steps: &[(String, usize)]) -> (u64, Option<u64>) {
    let mut reader = Reader::from_reader(xhtml);
    reader.config_mut().check_end_names = false;
    // For each element open (and the body's parent): how many children of each name so far.
    let mut counts: Vec<HashMap<String, usize>> = Vec::new();
    let (mut chars, mut at, mut matched) = (0u64, None, 0usize);
    let mut buf = Vec::new();
    loop {
        let event = match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) | Err(_) => break,
            Ok(event) => event,
        };
        match &event {
            Event::Start(e) | Event::Empty(e) => {
                let name = e.local_name().as_ref().to_ascii_lowercase();
                if counts.is_empty() {
                    // Nothing counts before the body: the path starts there.
                    if name != "body" {
                        buf.clear();
                        continue;
                    }
                    counts.push(HashMap::new());
                }
                // Open elements, the body's parent aside.
                let depth = counts.len() - 1;
                let nth = counts.last_mut().map_or(1, |c| {
                    let n = c.entry(name.clone()).or_insert(0);
                    *n += 1;
                    *n
                });
                if depth == matched && steps.get(matched).is_some_and(|(n, i)| *n == name && *i == nth) {
                    matched += 1;
                    at = Some(chars);
                }
                if matches!(event, Event::Start(_)) {
                    counts.push(HashMap::new());
                }
            }
            Event::End(_) if counts.len() > 1 => {
                counts.pop();
            }
            Event::Text(t) if !counts.is_empty() => chars += letters(t.as_ref()),
            Event::CData(t) if !counts.is_empty() => chars += letters(t.as_ref()),
            // `&amp;` and the like: a letter each, but for the spaces.
            Event::GeneralRef(r) if !counts.is_empty() => {
                let name: &str = r.as_ref();
                chars += u64::from(!matches!(name, "nbsp" | "#160" | "#xa0" | "#xA0" | "ensp" | "emsp" | "thinsp"));
            }
            _ => {}
        }
        buf.clear();
    }
    (chars, at)
}

/// The characters of `text` that aren't white space.
fn letters(text: &str) -> u64 {
    text.chars().filter(|c| !c.is_whitespace()).count() as u64
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use zip::write::SimpleFileOptions;

    use super::*;

    /// An EPUB of three chapters: 100 letters, 300 (in three paragraphs
    /// of 100, the second in two spans of 50), and 100.
    pub(crate) fn make_book(path: &Path) {
        let page = |body: &str| {
            format!(
                "<?xml version=\"1.0\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>Not counted</title>\
                 </head><body>{body}</body></html>"
            )
        };
        let x = |n: usize| "x".repeat(n);
        let two = format!(
            "<div>\n  <h1/><p>{} </p>\n  <p><span>{}</span><br/><span>{}&amp;</span></p>\n  <p>{}</p>\n</div>",
            x(100),
            x(50),
            x(49),
            x(100)
        );
        let mut z = zip::ZipWriter::new(File::create(path).unwrap());
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let files = [
            ("mimetype", "application/epub+zip".to_owned()),
            (
                "META-INF/container.xml",
                r#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#.to_owned(),
            ),
            (
                "OEBPS/content.opf",
                r#"<package xmlns="http://www.idpf.org/2007/opf"><manifest>
                    <item id="c" href="text/three.xhtml"/><item id="a" href="text/one.xhtml"/>
                    <item id="b" href="text/two%20b.xhtml"/><item id="css" href="style.css"/>
                   </manifest><spine><itemref idref="a"/><itemref idref="b"/><itemref idref="c"/></spine></package>"#
                    .to_owned(),
            ),
            ("OEBPS/text/one.xhtml", page(&format!("<p>{}</p>", x(100)))),
            ("OEBPS/text/two b.xhtml", page(&two)),
            ("OEBPS/text/three.xhtml", page(&format!("<p>{}</p>", x(100)))),
        ];
        for (name, text) in files {
            z.start_file(name, opts).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn a_position_is_as_far_as_the_text_before_it() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("book.epub");
        make_book(&path);
        let mut book = BookText::open(&path).unwrap();
        assert_eq!(book.total, 500);
        let mut at = |position: &str| book.progress(position).map(|p| (p * 1000.0).round() / 1000.0);
        // The first file's start, the second's, and into it: by paragraph, then by span.
        assert_eq!(at("/body[1]/DocFragment[1]/body[1]/p[1]/text()[1].0"), Some(0.0));
        assert_eq!(at("/body[1]/DocFragment[2]/body[1]"), Some(0.2));
        assert_eq!(at("/body[1]/DocFragment[2]/body[1]/div[1]/p[2]/span[1]/text()[1].7"), Some(0.4));
        assert_eq!(at("/body[1]/DocFragment[2]/body[1]/div/p[2]/span[2]/text().0"), Some(0.5));
        assert_eq!(at("/body[1]/DocFragment[2]/body[1]/div[1]/p[3]"), Some(0.6));
        assert_eq!(at("/body[1]/DocFragment[3]/body[1]/p[1]"), Some(0.8));
        // A path the file doesn't have is as far as it does go: the div, the file.
        assert_eq!(at("/body[1]/DocFragment[2]/body[1]/div[1]/p[9]/span[1]"), Some(0.2));
        assert_eq!(at("/body[1]/DocFragment[3]/body[1]/table[4]"), Some(0.8));
        // Not places in the book's files.
        assert_eq!(at("/body[1]/DocFragment[4]/body[1]"), None);
        assert_eq!(at("/body[1]/DocFragment[0]/body[1]"), None);
        assert_eq!(at("/body[1]"), None);
        assert_eq!(at(""), None);

        // Anything but an EPUB has nothing to measure.
        let text = tmp.path().join("notes.epub");
        std::fs::write(&text, "not a zip").unwrap();
        assert!(BookText::open(&text).is_none());
        assert!(BookText::open(&tmp.path().join("gone.epub")).is_none());
    }
}
