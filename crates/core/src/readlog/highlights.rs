//! Highlights and notes: the passages someone marked in a book and what
//! they wrote about them, kept in the log beside the book's sittings.
//!
//! They come from the same places the reading does: Kobo's software keeps
//! them in its database ([`super::kobo::highlights`]), Kobalt in its own
//! ([`super::kobalt::highlights`]), KOReader in the file beside each book
//! ([`super::sidecar`]). A book with highlights and no
//! sittings is in the log for those alone.
//!
//! A device's highlights are the ones it has now. For a book it brings any
//! of, those of that book from that device that it no longer has were
//! deleted there, and go from the log too. A book it brings none of keeps
//! what the log has: the book may only be off the device.

use std::collections::HashSet;

use rusqlite::params;
use serde::Serialize;

use super::{Document, ReaderId, ReadingLog, Source, document_id};
use crate::error::Result;

/// A highlight as an importer read it.
#[derive(Debug, Clone, PartialEq)]
pub struct NewHighlight {
    /// The reader's own name for it, or what stands for one where it gives
    /// none (when it was made): one seen again is that one, whatever
    /// changed about it.
    pub id: String,
    /// The passage marked. Empty for a note on its own.
    pub text: String,
    /// What was written about it.
    pub note: Option<String>,
    /// The chapter it's in, as the reader names it.
    pub chapter: Option<String>,
    /// Where in the book it is (0–1), for putting a book's in order: as
    /// near as the reader says, which for some is no nearer than the
    /// chapter. Not for showing as how far through the book it is.
    pub position: Option<f64>,
    /// When it was made, where the reader's clock was set by then, and when
    /// it was last changed (seconds since the epoch).
    pub made: Option<i64>,
    pub changed: Option<i64>,
}

/// A stored highlight.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Highlight {
    pub id: i64,
    /// The stored book it's in.
    pub document: i64,
    pub source: Source,
    /// The passage marked. Empty for a note on its own.
    pub text: String,
    pub note: Option<String>,
    pub chapter: Option<String>,
    /// See [`NewHighlight::position`].
    pub position: Option<f64>,
    /// Seconds since the epoch (UTC).
    pub made: Option<i64>,
    pub changed: Option<i64>,
}

impl ReadingLog {
    /// Take in the highlights one of `reader`'s devices has, book by book
    /// (see the module's notes on what goes). Returns how many were new,
    /// changed or gone.
    pub fn highlight(
        &mut self,
        reader: ReaderId,
        source: Source,
        device: Option<&str>,
        books: &[(Document, Vec<NewHighlight>)],
    ) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut told = 0;
        for (document, highlights) in books {
            if highlights.is_empty() {
                continue;
            }
            let id = home(&tx, reader, document)?;
            let brought: HashSet<&str> = highlights.iter().map(|h| h.id.as_str()).collect();
            let stored = tx
                .prepare_cached(
                    "SELECT id, external_id FROM highlights WHERE document_id = ?1 AND source = ?2 AND device IS ?3",
                )?
                .query_map(params![id, source.as_str(), device], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (row, external) in stored {
                if !brought.contains(external.as_str()) {
                    told += tx.execute("DELETE FROM highlights WHERE id = ?1", [row])?;
                }
            }
            for h in highlights {
                // A reader that doesn't say where one is this time leaves what was known.
                told += tx.execute(
                    "INSERT INTO highlights (document_id, source, external_id, device, text, note, chapter,
                       position, made, changed)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                     ON CONFLICT (document_id, source, external_id) DO UPDATE SET
                       device = excluded.device, text = excluded.text, note = excluded.note,
                       chapter = coalesce(excluded.chapter, highlights.chapter),
                       position = coalesce(excluded.position, highlights.position),
                       made = excluded.made, changed = excluded.changed
                     WHERE highlights.device IS NOT excluded.device OR highlights.text IS NOT excluded.text
                        OR highlights.note IS NOT excluded.note OR highlights.made IS NOT excluded.made
                        OR highlights.changed IS NOT excluded.changed
                        OR (excluded.chapter IS NOT NULL AND highlights.chapter IS NOT excluded.chapter)
                        OR (excluded.position IS NOT NULL AND highlights.position IS NOT excluded.position)",
                    params![
                        id,
                        source.as_str(),
                        h.id,
                        device,
                        h.text,
                        h.note,
                        h.chapter,
                        h.position,
                        h.made,
                        h.changed
                    ],
                )?;
            }
        }
        tx.commit()?;
        Ok(told)
    }

    /// Every highlight in `reader`'s books: book by book, each book's in
    /// the order they come in it (those with no place known after the rest,
    /// oldest first).
    pub fn highlights(&self, reader: ReaderId) -> Result<Vec<Highlight>> {
        let mut stmt = self.conn.prepare(
            "SELECT h.id, h.document_id, h.source, h.text, h.note, h.chapter, h.position, h.made, h.changed
             FROM highlights h JOIN documents d ON d.id = h.document_id
             WHERE d.reader_id = ?1
             ORDER BY h.document_id, h.position IS NULL, h.position, h.made, h.id",
        )?;
        let rows = stmt.query_map([reader], |r| {
            let source: String = r.get(2)?;
            Ok((
                source,
                Highlight {
                    id: r.get(0)?,
                    document: r.get(1)?,
                    source: Source::KoReader,
                    text: r.get(3)?,
                    note: r.get(4)?,
                    chapter: r.get(5)?,
                    position: r.get(6)?,
                    made: r.get(7)?,
                    changed: r.get(8)?,
                },
            ))
        })?;
        let mut highlights = Vec::new();
        for row in rows {
            let (source, highlight) = row?;
            // A source a newer Magnitide wrote is left out, not guessed at.
            if let Some(source) = Source::parse(&source) {
                highlights.push(Highlight { source, ..highlight });
            }
        }
        Ok(highlights)
    }
}

/// The stored book of `reader`'s that `document`'s highlights belong to,
/// adding it if the log has no such book. What the log has of a book it
/// knows is left as it is: a reader's note of a book's highlights says
/// less of the book than its record of the reading did.
fn home(tx: &rusqlite::Transaction<'_>, reader: ReaderId, document: &Document) -> Result<i64> {
    let (by, name) = match document.fingerprint.as_deref().filter(|f| !f.is_empty()) {
        Some(fingerprint) => ("fingerprint = ?2", fingerprint),
        // Without one, by title where one book of theirs has it.
        None => ("lower(trim(title)) = lower(trim(?2)) AND trim(?2) != ''", document.title.as_str()),
    };
    let mut stmt = tx.prepare_cached(&format!("SELECT id FROM documents WHERE reader_id = ?1 AND {by} LIMIT 2"))?;
    let mut found = stmt.query_map(params![reader, name], |r| r.get::<_, i64>(0))?;
    let first = found.next().transpose()?;
    let only = first.filter(|_| found.next().is_none());
    drop(found);
    match only {
        Some(id) => Ok(id),
        // New to the log, or one of several with the title: then the one
        // with these authors too, which is added if there's none.
        None => document_id(tx, reader, document),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::readlog::{LOCAL_READER, NewSession};

    fn doc(fingerprint: Option<&str>, title: &str) -> Document {
        Document::named(fingerprint.map(str::to_owned), title.into(), vec!["Frank Herbert".into()])
    }

    fn marked(id: &str, text: &str, position: Option<f64>, made: i64) -> NewHighlight {
        NewHighlight {
            id: id.into(),
            text: text.into(),
            note: None,
            chapter: None,
            position,
            made: Some(made),
            changed: None,
        }
    }

    fn sitting(started: i64, ended: i64) -> NewSession {
        NewSession {
            id: None,
            started,
            ended,
            active_secs: ended - started,
            pages: 3,
            start_progress: None,
            end_progress: None,
        }
    }

    /// (text, note) of every highlight, in the order the log gives them.
    fn texts(log: &ReadingLog) -> Vec<(String, Option<String>)> {
        log.highlights(LOCAL_READER).unwrap().into_iter().map(|h| (h.text, h.note)).collect()
    }

    #[test]
    fn a_books_highlights_are_kept_in_the_order_they_come_in_it() {
        let mut log = ReadingLog::in_memory().unwrap();
        let dune = doc(Some("abc"), "Dune");
        log.import(LOCAL_READER, Source::KoReader, None, &[(dune.clone(), vec![sitting(1_000, 1_600)])]).unwrap();
        let brought = vec![
            marked("c", "no place known", None, 50),
            marked("b", "later in the book", Some(0.8), 100),
            NewHighlight {
                note: Some("the litany".into()),
                chapter: Some("Book One".into()),
                changed: Some(400),
                ..marked("a", "Fear is the mind-killer.", Some(0.1), 300)
            },
        ];
        assert_eq!(
            log.highlight(LOCAL_READER, Source::KoReader, Some("Sage"), &[(dune.clone(), brought.clone())]).unwrap(),
            3
        );
        // They're the book's the log already had.
        assert_eq!(log.documents(LOCAL_READER).unwrap().len(), 1);
        let stored = log.highlights(LOCAL_READER).unwrap();
        assert_eq!(
            stored.iter().map(|h| h.text.as_str()).collect::<Vec<_>>(),
            ["Fear is the mind-killer.", "later in the book", "no place known"]
        );
        assert_eq!(
            (stored[0].note.as_deref(), stored[0].chapter.as_deref(), stored[0].made, stored[0].changed),
            (Some("the litany"), Some("Book One"), Some(300), Some(400))
        );
        assert_eq!(stored[0].source, Source::KoReader);
        // The same again changes nothing.
        assert_eq!(log.highlight(LOCAL_READER, Source::KoReader, Some("Sage"), &[(dune, brought)]).unwrap(), 0);
        assert_eq!(log.highlights(LOCAL_READER).unwrap(), stored);
    }

    #[test]
    fn one_changed_on_the_device_changes_and_one_deleted_there_goes() {
        let mut log = ReadingLog::in_memory().unwrap();
        let dune = doc(Some("abc"), "Dune");
        let emma = doc(Some("def"), "Emma");
        let first = [
            (
                dune.clone(),
                vec![marked("a", "Fear is the mind-killer.", Some(0.1), 300), marked("b", "a slip", Some(0.2), 310)],
            ),
            (emma.clone(), vec![marked("a", "handsome, clever, and rich", Some(0.0), 320)]),
        ];
        assert_eq!(log.highlight(LOCAL_READER, Source::Kobo, Some("Libra"), &first).unwrap(), 3);

        // A note written on one, the slip deleted; Emma is off the device.
        let noted = NewHighlight {
            note: Some("the litany".into()),
            changed: Some(900),
            // Where it is isn't said this time: what was known stays.
            position: None,
            ..marked("a", "Fear is the mind-killer.", None, 300)
        };
        assert_eq!(
            log.highlight(LOCAL_READER, Source::Kobo, Some("Libra"), &[(dune.clone(), vec![noted])]).unwrap(),
            2
        );
        assert_eq!(
            texts(&log),
            [
                ("Fear is the mind-killer.".to_owned(), Some("the litany".to_owned())),
                ("handsome, clever, and rich".to_owned(), None)
            ]
        );
        assert_eq!(log.highlights(LOCAL_READER).unwrap()[0].position, Some(0.1));

        // Another device's of the same book are its own: neither takes the other's away.
        let tablet = vec![marked("z", "the spice must flow", Some(0.5), 990)];
        assert_eq!(
            log.highlight(LOCAL_READER, Source::KoReader, Some("Tablet"), &[(dune.clone(), tablet)]).unwrap(),
            1
        );
        assert_eq!(texts(&log).len(), 3);
        // A device that brings nothing of a book leaves what the log has of it.
        assert_eq!(log.highlight(LOCAL_READER, Source::Kobo, Some("Libra"), &[(dune, vec![])]).unwrap(), 0);
        assert_eq!(texts(&log).len(), 3);
    }

    #[test]
    fn highlights_find_their_book_or_bring_it() {
        let mut log = ReadingLog::in_memory().unwrap();
        // The log has Dune by its fingerprint, from its sittings.
        log.import(LOCAL_READER, Source::KoReader, None, &[(doc(Some("abc"), "Dune"), vec![sitting(1_000, 1_600)])])
            .unwrap();
        // Highlights that know only its title are that book's, and leave its authors be.
        let nameless = Document::named(None, " dune ".into(), vec![]);
        log.highlight(LOCAL_READER, Source::Kobo, None, &[(nameless, vec![marked("a", "one", None, 10)])]).unwrap();
        let documents = log.documents(LOCAL_READER).unwrap();
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].document.authors, ["Frank Herbert"]);
        assert_eq!(log.highlights(LOCAL_READER).unwrap()[0].document, documents[0].id);

        // A book the log has no reading of is in it for its highlights.
        log.highlight(LOCAL_READER, Source::Kobo, None, &[(doc(None, "Emma"), vec![marked("b", "two", None, 20)])])
            .unwrap();
        let documents = log.documents(LOCAL_READER).unwrap();
        assert_eq!(documents.iter().map(|d| d.document.title.as_str()).collect::<Vec<_>>(), ["Dune", "Emma"]);
        // And again, the same book.
        log.highlight(LOCAL_READER, Source::Kobo, None, &[(doc(None, "Emma"), vec![marked("b", "two", None, 20)])])
            .unwrap();
        assert_eq!(log.documents(LOCAL_READER).unwrap().len(), 2);

        // Someone else's are theirs, and go with them.
        let ana = log.add_reader("ana").unwrap();
        log.highlight(ana.id, Source::Kobo, None, &[(doc(Some("abc"), "Dune"), vec![marked("a", "hers", None, 30)])])
            .unwrap();
        assert_eq!(log.highlights(LOCAL_READER).unwrap().len(), 2);
        assert_eq!(log.highlights(ana.id).unwrap().len(), 1);
        log.remove_reader(ana.id).unwrap();
        assert_eq!(log.highlights(ana.id).unwrap().len(), 0);
        assert_eq!(log.highlights(LOCAL_READER).unwrap().len(), 2);
    }
}
