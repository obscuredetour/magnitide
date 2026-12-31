//! What to send to Pagebound and how its requests are written, with no
//! network or host in it, so it's tested natively. The request bodies
//! follow what ShelfSync (github.com/Lyfts/ShelfSync, MIT) sends, which
//! follows what pagebound.co's own pages send.

use serde_json::{Value, json};

/// Where a day's reading of a book ended.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayEnd {
    /// Days since 1970-01-01, in the reader's own days (see `day-starts`).
    pub day: i64,
    /// 0–100.
    pub percent: f64,
}

/// Sittings as (day, progress 0–1 at the end) to the furthest point reached
/// on each day, oldest first. A sitting that doesn't know the book's length
/// says nothing.
pub fn day_ends(sittings: &[(i64, Option<f64>)]) -> Vec<DayEnd> {
    let mut days: Vec<DayEnd> = Vec::new();
    let mut sorted: Vec<(i64, f64)> = sittings.iter().filter_map(|(d, p)| Some((*d, (*p)?))).collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    for (day, progress) in sorted {
        let percent = (progress * 100.0).clamp(0.0, 100.0);
        match days.last_mut() {
            Some(last) if last.day == day => last.percent = last.percent.max(percent),
            _ => days.push(DayEnd { day, percent }),
        }
    }
    days
}

/// The days of a book that was finished on `finished`: that day ends at the
/// book's end. A sitting never does (a reader notes the top of the page it's
/// on, so the last page reads as 99%), and it's the reader's or the user's
/// word that the book was read through. Not when it was read again since:
/// then the days are of that reading.
pub fn finished_on(mut days: Vec<DayEnd>, finished: i64) -> Vec<DayEnd> {
    match days.last_mut() {
        Some(last) if last.day == finished => last.percent = 100.0,
        Some(last) if last.day > finished => {}
        _ => days.push(DayEnd { day: finished, percent: 100.0 }),
    }
    days
}

/// What was last sent for a book, as its setting is written: `day:percent`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sent {
    pub day: i64,
    pub percent: u32,
}

impl Sent {
    pub fn parse(text: &str) -> Option<Sent> {
        let (day, percent) = text.split_once(':')?;
        Some(Sent { day: day.parse().ok()?, percent: percent.parse().ok()? })
    }

    pub fn write(&self) -> String {
        format!("{}:{}", self.day, self.percent)
    }
}

/// The days to send: those from the last one sent on, each going further
/// than everything before it, than Pagebound has (`there`, a whole percent)
/// and than what was sent. Progress never goes back, so a day the user
/// logged by hand that's already as far along is left alone.
pub fn to_send(days: &[DayEnd], sent: Option<Sent>, there: u32) -> Vec<DayEnd> {
    let mut at = there.max(sent.map_or(0, |s| s.percent));
    let mut out = Vec::new();
    for d in days {
        if sent.is_some_and(|s| d.day < s.day) {
            continue;
        }
        let whole = d.percent.floor() as u32;
        if whole > at {
            at = whole;
            out.push(*d);
        }
    }
    out
}

/// The civil date of a day number: (year, month 1–12, day).
pub fn civil(day: i64) -> (i64, u32, u32) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// A day as Pagebound writes dates: `12/3/2026`.
pub fn date(day: i64) -> String {
    let (y, m, d) = civil(day);
    format!("{m}/{d}/{y}")
}

/// A day for the user to read: `Dec 3`.
pub fn short_date(day: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (_, m, d) = civil(day);
    format!("{} {d}", MONTHS[(m - 1) as usize])
}

/// A date Pagebound gave (`2026-12-03…`) as it wants one back.
fn form_date(value: &Value) -> Option<String> {
    let text = value.as_str().filter(|t| !t.is_empty())?;
    let mut parts = text.get(..10)?.split('-');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(y), Some(m), Some(d)) if y.len() == 4 => {
            Some(format!("{}/{}/{y}", m.parse::<u32>().ok()?, d.parse::<u32>().ok()?))
        }
        _ => Some(text.to_owned()),
    }
}

/// A number however it was written (`12`, `"12"`, `12.0`).
fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}

fn pages(v: &Value) -> Option<u32> {
    number(v).filter(|n| *n >= 1.0).map(|n| n as u32)
}

/// An id as Pagebound wants it back: a number where it is one.
fn id(v: &Value) -> Value {
    match v {
        Value::String(s) => s.parse::<i64>().map_or_else(|_| v.clone(), Value::from),
        _ => v.clone(),
    }
}

/// A book in Pagebound's catalogue, from a search.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub id: Value,
    pub uuid: String,
    pub title: String,
    pub author: String,
    pub pages: Option<u32>,
}

/// The books of a search's answer, best first.
pub fn hits(answer: &Value) -> Vec<Hit> {
    let Some(hits) = answer["hits"].as_array() else { return Vec::new() };
    hits.iter()
        .filter_map(|h| {
            let doc = &h["document"];
            Some(Hit {
                id: Some(&doc["id"]).filter(|v| !v.is_null())?.clone(),
                uuid: doc["uuid"].as_str().filter(|u| !u.is_empty())?.to_owned(),
                title: doc["title"].as_str().unwrap_or("Untitled").to_owned(),
                author: doc["author_name"].as_str().or(doc["author"].as_str()).unwrap_or("").to_owned(),
                pages: pages(&doc["page_count"]),
            })
        })
        .collect()
}

/// A title without a subtitle or a bracketed note ("(Series #1)").
pub fn main_title(title: &str) -> &str {
    title.split([':', '(', '[']).next().map(str::trim).filter(|t| !t.is_empty()).unwrap_or(title)
}

/// Letters and digits, lowercased, of the main title.
fn plain(text: &str) -> String {
    main_title(text).chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whether a search result is plainly the book: the same title, and an
/// author's last name in its author.
pub fn same_book(hit: &Hit, title: &str, authors: &[String]) -> bool {
    if plain(&hit.title).is_empty() || plain(&hit.title) != plain(title) {
        return false;
    }
    let theirs = plain(&hit.author);
    authors.iter().any(|a| {
        // "Herbert, Frank" and "Frank Herbert" both.
        let last = a.split(',').next().filter(|_| a.contains(',')).or_else(|| a.split_whitespace().last());
        last.map(plain).is_some_and(|l| !l.is_empty() && theirs.contains(&l))
    })
}

/// The user's copy of a book on Pagebound.
#[derive(Debug, Clone, PartialEq)]
pub struct Shelved {
    pub user_book_id: Value,
    /// What its address is made of.
    pub key: String,
    /// `interested`, `current`, `finished`, `paused` or `dnf`.
    pub status: String,
    /// Whole percent.
    pub progress: u32,
    /// The reading in progress, where there's one.
    pub reading: Option<Value>,
    /// The user's edition's length, where they set one.
    pub pages: Option<u32>,
    /// As Pagebound gave it, for sending back what isn't changed.
    raw: Value,
}

/// A book on Pagebound as its page's data has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Remote {
    pub id: Value,
    pub pages: Option<u32>,
    pub shelved: Option<Shelved>,
}

/// `GET /api/v1/books/<uuid>`'s answer.
pub fn remote(answer: &Value) -> Option<Remote> {
    let book = answer.get("book")?;
    let book_pages = pages(&book["page_count"]);
    let shelved = book.get("user_book").filter(|u| u.is_object()).map(|u| {
        let current = Some(&u["current_reading_instance"])
            .filter(|r| !r["id"].is_null() && r["current"] != json!(false))
            .or_else(|| {
                u["reading_instances"].as_array()?.iter().find(|r| r["current"] == json!(true) && !r["id"].is_null())
            });
        Shelved {
            user_book_id: id(current.map(|r| &r["user_book_id"]).filter(|v| !v.is_null()).unwrap_or(&u["id"])),
            key: u["uuid"].as_str().map_or_else(|| u["id"].to_string(), str::to_owned),
            status: u["status"].as_str().unwrap_or("").to_owned(),
            progress: number(&u["progress"]).map_or(0, |p| p.clamp(0.0, 100.0) as u32),
            reading: current.map(|r| r["id"].clone()),
            pages: pages(&u["total_page_count"]).or_else(|| current.and_then(|r| pages(&r["total_page_count"]))),
            raw: u.clone(),
        }
    });
    Some(Remote { id: id(&book["id"]), pages: book_pages, shelved })
}

/// `POST /api/v1/user_books`: put a book on the Currently Reading shelf,
/// begun on the first day it was read.
pub fn start_reading(book: &Value, began: i64, today: i64) -> Value {
    json!({
        "user_book": { "owned": false, "muted": false, "book_id": book, "status": "current" },
        "shelf_ids": [],
        "date": date(today),
        "started_reading_at": date(began),
        // Pagebound's own pages send a date here for an unfinished book too.
        "finished_reading_at": date(today),
        "challenge_year": null,
        "format": "print",
        "tracking_mode": "pages",
        "total_page_count": "",
        "total_minutes": null,
    })
}

/// `PUT /api/v1/user_books/<key>`: move a book the user was interested in or
/// had paused to Currently Reading, with everything else as it was.
pub fn resume_reading(shelved: &Shelved, began: i64, today: i64) -> Value {
    shelve(shelved, began, today, None)
}

/// `PUT /api/v1/user_books/<key>`: move a book being read to Finished, on
/// the day it was. As Pagebound's own page does, that counts it towards
/// that year's reading goal.
pub fn finish_reading(shelved: &Shelved, began: i64, today: i64, finished: i64) -> Value {
    shelve(shelved, began, today, Some(finished))
}

fn shelve(shelved: &Shelved, began: i64, today: i64, finished: Option<i64>) -> Value {
    let u = &shelved.raw;
    let reading = &u["current_reading_instance"];
    let either = |name: &str| Some(&reading[name]).filter(|v| !v.is_null()).unwrap_or(&u[name]).clone();
    let on = |a: &str, b: &str| form_date(&reading[a]).or_else(|| form_date(&reading[b])).or_else(|| form_date(&u[b]));
    let shelves: Vec<Value> = u["shelves"]
        .as_array()
        .map(|s| {
            s.iter()
                .map(|s| {
                    if s.is_object() {
                        Some(&s["id"]).filter(|i| !i.is_null()).unwrap_or(&s["shelf_id"]).clone()
                    } else {
                        s.clone()
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    json!({
        "user_book": { "owned": u["owned"] == json!(true), "muted": u["muted"] == json!(true) },
        "shelf_ids": shelves,
        "status": if finished.is_some() { "finished" } else { "current" },
        "date": Some(&u["date_added"]).filter(|d| !d.is_null()).cloned().unwrap_or_else(|| date(today).into()),
        "started_reading_at": on("started_reading_at_date", "started_reading_at").unwrap_or_else(|| date(began)),
        "finished_reading_at": match finished {
            Some(day) => date(day),
            None => on("finished_reading_at_date", "finished_reading_at").unwrap_or_else(|| date(today)),
        },
        "challenge_year": match finished {
            Some(day) => civil(day).0.into(),
            None => either("challenge_year"),
        },
        "format": Some(either("format")).filter(|f| !f.is_null()).unwrap_or_else(|| "print".into()),
        "tracking_mode": Some(either("tracking_mode")).filter(|f| !f.is_null()).unwrap_or_else(|| "pages".into()),
        "total_page_count": "",
        "total_minutes": number(&u["total_minutes"]).unwrap_or(0.0),
    })
}

/// `POST /api/v1/reading_updates`: where a day's reading ended, dated that
/// day. With the edition's length known the page is sent too, and the
/// percent is the page's (Pagebound floors it). `quiet` keeps it out of
/// the feed.
pub fn progress_update(shelved: &Shelved, length: Option<u32>, end: DayEnd, quiet: bool) -> Value {
    let whole = end.percent.floor().clamp(0.0, 100.0) as u32;
    let page = length.map(|total| ((end.percent / 100.0 * f64::from(total)).round() as u32).min(total));
    let percent = match (page, length) {
        (Some(page), Some(total)) => page * 100 / total,
        _ => whole,
    };
    let page = page.map(|p| Value::from(p.to_string())).unwrap_or(Value::Null);
    json!({
        "reading_update": {
            "user_book_id": shelved.user_book_id,
            "date": date(end.day),
            "reading_instance_id": shelved.reading,
            "total_progress": percent,
            "total_pages_read": page,
        },
        "user_book": {
            "current_page": page,
            "total_page_count": length,
            "current_minute": null,
            "total_minutes": null,
        },
        "no_broadcast": quiet,
        "progress_method": "percent",
    })
}

/// Text for a form or a query (`a b&c` → `a+b%26c`).
pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(day: i64, percent: f64) -> DayEnd {
        DayEnd { day, percent }
    }

    #[test]
    fn dates_are_written_pagebounds_way() {
        assert_eq!(date(0), "1/1/1970");
        assert_eq!(date(20_819), "1/1/2027");
        assert_eq!(date(20_818), "12/31/2026");
        assert_eq!(date(19_782), "2/29/2024");
        assert_eq!(short_date(20_790), "Dec 3");
        assert_eq!(form_date(&json!("2026-12-03T10:00:00Z")).as_deref(), Some("12/3/2026"));
        assert_eq!(form_date(&json!("")), None);
    }

    #[test]
    fn a_day_ends_at_the_furthest_point_reached() {
        let days = day_ends(&[(11, Some(0.30)), (10, Some(0.12)), (10, Some(0.2)), (11, Some(0.25)), (12, None)]);
        assert_eq!(days, vec![day(10, 20.0), day(11, 30.0)]);
    }

    #[test]
    fn only_reading_past_what_pagebound_has_is_sent() {
        let days = [day(10, 20.9), day(11, 30.0), day(12, 30.4), day(13, 45.0)];
        // Nothing sent yet, Pagebound at 25% (logged by hand): day 10 is covered.
        assert_eq!(to_send(&days, None, 25), vec![day(11, 30.0), day(13, 45.0)]);
        // Sent through day 11 at 30%: only what's new.
        assert_eq!(to_send(&days, Some(Sent { day: 11, percent: 30 }), 30), vec![day(13, 45.0)]);
        // More reading on the day last sent goes again.
        let more = [day(11, 38.0)];
        assert_eq!(to_send(&more, Some(Sent { day: 11, percent: 30 }), 30), vec![day(11, 38.0)]);
        // Pagebound is ahead: nothing, and never backwards.
        assert_eq!(to_send(&days, None, 60), vec![]);
        // Started over on Pagebound: days before the last one sent aren't sent again.
        assert_eq!(to_send(&days, Some(Sent { day: 13, percent: 45 }), 0), vec![]);
        assert_eq!(Sent::parse(&Sent { day: 13, percent: 45 }.write()), Some(Sent { day: 13, percent: 45 }));
    }

    #[test]
    fn a_search_result_is_the_book_when_title_and_author_agree() {
        let found = hits(&json!({ "hits": [
            { "document": { "id": 7, "uuid": "u-7", "title": "The Tainted Cup", "author_name": "Robert Jackson Bennett", "page_count": "410" } },
            { "document": { "id": 8, "uuid": "u-8", "title": "The Tainted Cup: Summary", "author_name": "Someone Else" } },
            { "document": { "title": "No id" } },
        ]}));
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].pages, Some(410));
        let authors = ["Bennett, Robert Jackson".to_owned()];
        assert!(same_book(&found[0], "The Tainted Cup (Shadow of the Leviathan #1)", &authors));
        assert!(same_book(&found[0], "the tainted cup", &["Robert Jackson Bennett".to_owned()]));
        assert!(!same_book(&found[1], "The Tainted Cup", &authors));
        assert!(!same_book(&found[0], "The Tainted Cup", &[]));
    }

    fn shelved_book() -> Value {
        json!({ "book": { "id": "7", "uuid": "u-7", "page_count": 410, "user_book": {
            "id": 55, "uuid": "ub-55", "status": "current", "progress": "25", "owned": true,
            "date_added": "2026-11-30", "shelves": [{ "id": 3 }],
            "current_reading_instance": { "id": 91, "user_book_id": "55", "current": true,
                "started_reading_at_date": "2026-12-01", "format": "ebook", "total_page_count": 400 },
        }}})
    }

    #[test]
    fn a_days_progress_is_dated_that_day() {
        let book = remote(&shelved_book()).unwrap();
        assert_eq!(book.id, json!(7));
        let shelved = book.shelved.unwrap();
        assert_eq!((shelved.progress, shelved.pages, shelved.key.as_str()), (25, Some(400), "ub-55"));
        let sent = progress_update(&shelved, shelved.pages.or(book.pages), day(20_790, 30.6), true);
        assert_eq!(
            sent,
            json!({
                "reading_update": { "user_book_id": 55, "date": "12/3/2026", "reading_instance_id": 91,
                    "total_progress": 30, "total_pages_read": "122" },
                "user_book": { "current_page": "122", "total_page_count": 400, "current_minute": null, "total_minutes": null },
                "no_broadcast": true,
                "progress_method": "percent",
            })
        );
        // No length known: the percent alone.
        let bare = progress_update(&shelved, None, day(20_790, 30.6), false);
        assert_eq!(bare["reading_update"]["total_progress"], json!(30));
        assert_eq!(bare["reading_update"]["total_pages_read"], Value::Null);
        assert_eq!(bare["user_book"]["total_page_count"], Value::Null);
    }

    #[test]
    fn a_book_is_started_on_the_day_it_was_first_read() {
        let book = remote(&json!({ "book": { "id": 7, "uuid": "u-7", "page_count": null } })).unwrap();
        assert_eq!(book.shelved, None);
        let start = start_reading(&book.id, 20_788, 20_790);
        assert_eq!(start["user_book"], json!({ "owned": false, "muted": false, "book_id": 7, "status": "current" }));
        assert_eq!(start["started_reading_at"], json!("12/1/2026"));
        assert_eq!(start["date"], json!("12/3/2026"));

        let mut paused = shelved_book();
        paused["book"]["user_book"]["status"] = json!("paused");
        let shelved = remote(&paused).unwrap().shelved.unwrap();
        let resume = resume_reading(&shelved, 20_780, 20_790);
        assert_eq!(resume["status"], json!("current"));
        assert_eq!(resume["user_book"], json!({ "owned": true, "muted": false }));
        assert_eq!(resume["shelf_ids"], json!([3]));
        assert_eq!(resume["started_reading_at"], json!("12/1/2026"));
        assert_eq!(resume["format"], json!("ebook"));
        assert_eq!(resume["date"], json!("2026-11-30"));

        // Finished: on the day it was, towards that year's goal, the rest as it was.
        let finish = finish_reading(&shelved, 20_780, 20_819, 20_818);
        assert_eq!(finish["status"], json!("finished"));
        assert_eq!(finish["finished_reading_at"], json!("12/31/2026"));
        assert_eq!(finish["challenge_year"], json!(2026));
        assert_eq!(finish["started_reading_at"], json!("12/1/2026"));
        assert_eq!(finish["shelf_ids"], json!([3]));
        assert_eq!(finish["format"], json!("ebook"));
    }

    #[test]
    fn the_day_a_book_was_finished_ends_at_its_end() {
        let day = |day, percent| DayEnd { day, percent };
        // The last sitting stopped at the top of the last page.
        assert_eq!(finished_on(vec![day(10, 97.0), day(11, 99.0)], 11), [day(10, 97.0), day(11, 100.0)]);
        // Said to be finished on a later day, or with no sitting that says how far it got.
        assert_eq!(finished_on(vec![day(10, 97.0)], 12), [day(10, 97.0), day(12, 100.0)]);
        assert_eq!(finished_on(vec![], 12), [day(12, 100.0)]);
        // Read again since: those days are the new reading's.
        assert_eq!(finished_on(vec![day(10, 99.0), day(20, 5.0)], 10), [day(10, 99.0), day(20, 5.0)]);
        // What goes is the whole book: the last page of the edition's length.
        let sent = Sent { day: 11, percent: 99 };
        assert_eq!(to_send(&finished_on(vec![day(11, 99.0)], 11), Some(sent), 99), [day(11, 100.0)]);
    }

    #[test]
    fn form_text_is_encoded() {
        assert_eq!(encode("a b&c=é"), "a+b%26c%3D%C3%A9");
    }
}
