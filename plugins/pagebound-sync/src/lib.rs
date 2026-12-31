//! Pagebound as a Magnitide library action: the reading an e-reader
//! recorded (Magnitide's reading log), sent to pagebound.co as each book's
//! progress, a day at a time.
//!
//! Pagebound has no public API. This speaks the one its website uses, as
//! ShelfSync (github.com/Lyfts/ShelfSync, MIT) worked it out: a Firebase
//! sign-in exchanged for Pagebound's own token, a Typesense search to find
//! a book, and the site's calls for a book's shelf and progress. The keys
//! below are the website's own public client keys.
//!
//! What's kept: a refresh token in the system keychain (never the
//! password), and in settings the email, which Pagebound book each of the
//! log's books is, and how far each was last sent.

// The component exports the action; a native build (`cargo test`) only checks src/plan.rs.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use std::collections::BTreeMap;

use magnitide_plugin_sdk::prelude::*;
use serde_json::{Value, json};

pub mod plan;

use plan::{DayEnd, Hit, Sent};

const SIGN_IN: &str = "https://identitytoolkit.googleapis.com/v1/accounts:signInWithPassword";
const REFRESH: &str = "https://securetoken.googleapis.com/v1/token";
const FIREBASE_KEY: &str = "AIzaSyDCfBJ51pRZgHueBfBz0KNDiPNev1ClnGg";
const API: &str = "https://prod-pagebound-api.onrender.com";
const SEARCH: &str = "https://hztadco4ku1vqi6lp.a1.typesense.net";
const SEARCH_KEY: &str = "SgSrp2Vx4V4wjJAwnME6uWUufNdi9BxM";
const AGENT: &str = concat!("Magnitide-Pagebound/", env!("CARGO_PKG_VERSION"));

/// The keychain's name for the sign-in.
const TOKEN: &str = "refresh-token";
/// Books read this recently are asked about when Pagebound's book for them isn't known.
const RECENT_DAYS: i64 = 45;
/// The hour a reading day starts unless the user says: reading past midnight is the day before's.
const DAY_STARTS: i64 = 4;

struct Pagebound;

impl LibraryAction for Pagebound {
    fn menu() -> Vec<MenuItem> {
        let item = |id: &str, text: &str| MenuItem { id: id.into(), text: text.into(), needs_selection: false };
        vec![
            item("review", "Review and Sync…"),
            item("sync", "Sync Now"),
            item("signin", "Sign In…"),
            item("day", "Day Starts At…"),
            item("signout", "Sign Out"),
        ]
    }

    fn run(item: String, _selection: Vec<u64>) -> Result<String, String> {
        match item.as_str() {
            "review" => sync(true),
            "sync" => sync(false),
            "signin" => sign_in(),
            "day" => day_starts_at(),
            "signout" => {
                secrets::remove(TOKEN)?;
                Ok("Signed out of Pagebound".into())
            }
            other => Err(format!("unknown menu item {other}")),
        }
    }
}

fn day_starts() -> i64 {
    settings::get("day-starts").and_then(|h| h.parse().ok()).filter(|h| (0..=12).contains(h)).unwrap_or(DAY_STARTS)
}

fn day_starts_at() -> Result<String, String> {
    let now = day_starts();
    let question = format!(
        "The hour a reading day starts, 0 to 12. Reading before it counts as the day before's, \
         so a sitting that runs past midnight stays on the day it began. Now {now}."
    );
    let Some(answer) = ui::ask_text(&question, &now.to_string()) else { return Ok("Left as it was".into()) };
    let hour: i64 = answer.trim().parse().ok().filter(|h| (0..=12).contains(h)).ok_or("An hour from 0 to 12")?;
    settings::set("day-starts", &hour.to_string())?;
    Ok(format!("A reading day starts at {hour}:00"))
}

// ---- Requests ----

struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Pagebound's or Firebase's own words for what went wrong, where it gave any.
    fn message(&self) -> Option<&str> {
        self.body["error"]["message"].as_str().or(self.body["message"].as_str()).or(self.body["error"].as_str())
    }
}

/// One request; `what` names it in the log, with no keys or tokens in it.
fn send(what: &str, method: &str, url: &str, headers: &[(&str, &str)], body: Option<String>) -> Result<Answer, String> {
    let mut all = vec![("Accept", "application/json"), ("User-Agent", AGENT)];
    all.extend_from_slice(headers);
    let req = http::Request {
        method: method.into(),
        url: url.into(),
        headers: all.iter().map(|(n, v)| http::Header { name: (*n).into(), value: (*v).into() }).collect(),
        body: body.map(String::into_bytes),
    };
    let resp = http::fetch(&req).map_err(|e| format!("{what}: {e}"))?;
    log::info(format!("{method} {what} → {}", resp.status));
    Ok(Answer { status: resp.status, body: serde_json::from_slice(&resp.body).unwrap_or(Value::Null) })
}

/// A signed-in session: Pagebound's token for this run. Never kept.
struct Session {
    token: String,
}

/// Trade a Firebase id token for Pagebound's own.
fn exchange(id_token: &str) -> Result<Session, String> {
    let body = json!({ "id_token": id_token }).to_string();
    // The website sends this literal bearer before it has a token of Pagebound's.
    let headers = [("Content-Type", "application/json"), ("Authorization", "Bearer null")];
    let a =
        send("/api/v1/auth/firebase_auth", "POST", &format!("{API}/api/v1/auth/firebase_auth"), &headers, Some(body))?;
    match a.body["token"].as_str() {
        Some(token) if a.ok() => Ok(Session { token: token.to_owned() }),
        _ => Err(format!(
            "Pagebound didn't accept the sign-in ({})",
            a.message().map_or(format!("HTTP {}", a.status), str::to_owned)
        )),
    }
}

/// The session of the saved sign-in; none when there's no sign-in.
fn session() -> Result<Option<Session>, String> {
    let Some(refresh) = secrets::get(TOKEN)? else { return Ok(None) };
    let body = format!("grant_type=refresh_token&refresh_token={}", plan::encode(&refresh));
    let headers = [("Content-Type", "application/x-www-form-urlencoded")];
    let a = send("sign-in refresh", "POST", &format!("{REFRESH}?key={FIREBASE_KEY}"), &headers, Some(body))?;
    let Some(id_token) = a.body["id_token"].as_str().filter(|_| a.ok()) else {
        return Err(if a.status == 400 || a.status == 401 || a.status == 403 {
            "The Pagebound sign-in has expired: sign in again (Plugins › Pagebound › Sign In…)".to_owned()
        } else {
            format!("Couldn't renew the Pagebound sign-in (HTTP {})", a.status)
        });
    };
    // Firebase may hand out a new refresh token; the old one stops working then.
    if let Some(new) = a.body["refresh_token"].as_str().filter(|n| *n != refresh) {
        secrets::set(TOKEN, new)?;
    }
    exchange(id_token).map(Some)
}

fn sign_in() -> Result<String, String> {
    let before = settings::get("email").unwrap_or_default();
    let Some(email) = ui::ask_text(
        "The email you sign in to Pagebound with",
        if before.is_empty() { "you@example.com" } else { &before },
    ) else {
        return Ok("Not signed in".into());
    };
    let email = Some(email.trim()).filter(|e| !e.is_empty()).map_or(before, str::to_owned);
    if email.is_empty() {
        return Err("An email is needed".into());
    }
    let question = format!(
        "The Pagebound password for {email}. It's sent to Pagebound's sign-in once and not kept: \
         what's kept, in the system keychain, is the token the sign-in gives back."
    );
    let Some(password) = ui::ask_secret(&question, "Password").filter(|p| !p.is_empty()) else {
        return Ok("Not signed in".into());
    };
    ui::status("Signing in…");
    let body =
        json!({ "clientType": "CLIENT_TYPE_WEB", "email": email, "password": password, "returnSecureToken": true });
    let headers = [("Content-Type", "application/json")];
    let a = send("sign-in", "POST", &format!("{SIGN_IN}?key={FIREBASE_KEY}"), &headers, Some(body.to_string()))?;
    let (Some(id_token), Some(refresh)) = (a.body["idToken"].as_str(), a.body["refreshToken"].as_str()) else {
        return Err(match a.message() {
            Some(m) if m.contains("INVALID") || m.contains("EMAIL_NOT_FOUND") => {
                "Pagebound didn't accept that email and password".into()
            }
            Some(m) => format!("Sign-in failed: {m}"),
            None => format!("Sign-in failed (HTTP {})", a.status),
        });
    };
    // Only a sign-in Pagebound itself takes is worth keeping.
    exchange(id_token)?;
    secrets::set(TOKEN, refresh)?;
    settings::set("email", &email)?;
    Ok(format!("Signed in to Pagebound as {email}"))
}

impl Session {
    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Answer, String> {
        let bearer = format!("Bearer {}", self.token);
        let headers = [("Content-Type", "application/json"), ("Authorization", bearer.as_str())];
        let a = send(path, method, &format!("{API}{path}"), &headers, body.map(Value::to_string))?;
        if !a.ok() {
            // What Pagebound said is how this plugin gets fixed when the site changes.
            let said: String = a.body.to_string().chars().take(300).collect();
            log::warn(format!("{method} {path}: HTTP {} {said}", a.status));
        }
        Ok(a)
    }

    /// A call that must work, or an error in Pagebound's words.
    fn done(&self, method: &str, path: &str, body: &Value, doing: &str) -> Result<Answer, String> {
        let a = self.call(method, path, Some(body))?;
        if a.ok() {
            Ok(a)
        } else {
            Err(format!("{doing}: {}", a.message().map_or(format!("HTTP {}", a.status), str::to_owned)))
        }
    }

    fn book(&self, uuid: &str) -> Result<plan::Remote, String> {
        let a = self.call("GET", &format!("/api/v1/books/{}", plan::encode(uuid)), None)?;
        plan::remote(&a.body)
            .filter(|_| a.ok())
            .ok_or_else(|| format!("Pagebound didn't give the book (HTTP {})", a.status))
    }
}

/// Pagebound's books of a title, the most shelved first. By the title
/// alone: with the author in the query, books about the author outrank
/// the book itself.
fn search(title: &str) -> Result<Vec<Hit>, String> {
    let url = format!(
        "{SEARCH}/collections/books/documents/search?q={}&query_by=title&limit=8&num_typos=2\
         &sort_by=_text_match%3Adesc%2Crating_count%3Adesc",
        plan::encode(plan::main_title(title))
    );
    let a = send("book search", "GET", &url, &[("X-TYPESENSE-API-KEY", SEARCH_KEY)], None)?;
    if !a.ok() {
        return Err(format!("Pagebound's book search failed (HTTP {})", a.status));
    }
    Ok(plan::hits(&a.body))
}

// ---- Which Pagebound book a logged book is ----

/// A logged book's Pagebound book, as its setting is kept.
enum Link {
    Book {
        uuid: String,
        title: String,
    },
    /// The user said it isn't on Pagebound, or not to send it.
    Never,
}

fn link_of(document: u64) -> Option<Link> {
    let text = settings::get(&format!("link.{document}"))?;
    if text == "never" {
        return Some(Link::Never);
    }
    let v: Value = serde_json::from_str(&text).ok()?;
    Some(Link::Book { uuid: v["uuid"].as_str()?.to_owned(), title: v["title"].as_str().unwrap_or("").to_owned() })
}

/// Find a logged book on Pagebound: the search's result when it's plainly
/// the book, else the user's pick. None when they'd rather not say now.
fn find(book: &reading::LoggedBook) -> Result<Option<Link>, String> {
    let key = format!("link.{}", book.document);
    let hits = search(&book.title)?;
    let by = book.authors.join(", ");
    let picked = match hits.iter().position(|h| plan::same_book(h, &book.title, &book.authors)) {
        Some(i) => Some(i),
        None => {
            let mut rows: Vec<SelectItem> = hits
                .iter()
                .map(|h| SelectItem {
                    subtitle: h.author.clone(),
                    note: h.pages.map_or(String::new(), |p| format!("{p} pages")),
                    ..ui::item(h.title.clone())
                })
                .collect();
            rows.push(SelectItem {
                subtitle: "Don't ask about this book again".into(),
                ..ui::item("Not on Pagebound, or leave it out")
            });
            let question = if hits.is_empty() {
                format!("Pagebound's search found nothing for “{}” by {by}.", book.title)
            } else {
                format!("Which book on Pagebound is “{}” by {by}?", book.title)
            };
            match ui::select(&question, &rows, false).and_then(|p| p.first().copied()) {
                None => return Ok(None),
                Some(i) if i as usize >= hits.len() => {
                    settings::set(&key, "never")?;
                    return Ok(Some(Link::Never));
                }
                Some(i) => Some(i as usize),
            }
        }
    };
    let Some(hit) = picked.map(|i| &hits[i]) else { return Ok(None) };
    settings::set(&key, &json!({ "id": hit.id, "uuid": hit.uuid, "title": hit.title }).to_string())?;
    log::info(format!("“{}” is Pagebound's “{}” by {}", book.title, hit.title, hit.author));
    Ok(Some(Link::Book { uuid: hit.uuid.clone(), title: hit.title.clone() }))
}

// ---- Sync ----

/// A book with reading to send.
struct Pending {
    document: u64,
    title: String,
    uuid: String,
    remote: plan::Remote,
    /// The first day the log has reading of it.
    began: i64,
    /// None of them when Pagebound is as far along and the book only wants finishing.
    days: Vec<DayEnd>,
    /// The day it was finished, when the log says it was and Pagebound doesn't.
    finish: Option<i64>,
}

impl Pending {
    /// What's sent: every day, or only where the book stands now.
    fn days(&self, each: bool) -> &[DayEnd] {
        if each { &self.days } else { &self.days[self.days.len().saturating_sub(1)..] }
    }
}

/// Whether a book was moved to Finished on Pagebound, or is finished or
/// given up there by the user's own hand: either way, not to ask about again.
fn settled(document: u64) -> bool {
    settings::get(&format!("done.{document}")).is_some()
}

fn settle(document: u64) {
    // Going without only means asking again.
    let _ = settings::set(&format!("done.{document}"), "yes");
}

/// Whether finishing books is something the user has let through at a
/// review: until then it's only done at one.
fn finishes() -> bool {
    settings::get("finishes").as_deref() == Some("yes")
}

/// Where the log has a book: its last day of reading and how far that got.
fn stands(days: &[DayEnd]) -> Option<Sent> {
    days.last().map(|d| Sent { day: d.day, percent: d.percent.floor() as u32 })
}

/// Where the log had a book when Pagebound was last asked about it and had
/// nothing to gain (it's as far along there, or finished). Only a note to
/// save asking again: new reading outdates it, and a review doesn't look.
fn seen(document: u64) -> Option<Sent> {
    settings::get(&format!("seen.{document}")).and_then(|s| Sent::parse(&s))
}

fn see(document: u64, days: &[DayEnd]) {
    if let Some(at) = stands(days) {
        // Going without only means asking again.
        let _ = settings::set(&format!("seen.{document}"), &at.write());
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn sync(review: bool) -> Result<String, String> {
    if !review && settings::get("reviewed").is_none() {
        // By itself only after the user has seen once what it sends.
        return Ok("Nothing sent to Pagebound: use Review and Sync… once first".into());
    }
    ui::status("Reading the reading log…");
    let starts = day_starts() * 3600;
    let today = reading::local_day(now(), starts);
    let mut read: BTreeMap<u64, Vec<(i64, Option<f64>)>> = BTreeMap::new();
    for s in reading::sessions(None, None)? {
        read.entry(s.document).or_default().push((reading::local_day(s.started, starts), s.end_progress));
    }
    let books = reading::books()?;

    // Without the network first: which books have anything new since what was sent.
    let mut fresh = Vec::new();
    for book in &books {
        let Some(sittings) = read.get(&book.document) else { continue };
        let mut days = plan::day_ends(sittings);
        let last = sittings.iter().map(|s| s.0).max().unwrap_or(today);
        if days.is_empty() {
            // A reader that didn't know the book's length as it went: where the book stands now.
            let Some(percent) = book.percent else { continue };
            days.push(DayEnd { day: last, percent: f64::from(percent) });
        }
        // Finished, by the reader's word or the user's: that day ends at the book's end.
        let finished = match (book.status, book.finished) {
            (Some(reading::ReadStatus::Finished), Some(at)) => Some(reading::local_day(at, starts)),
            _ => None,
        };
        if let Some(day) = finished {
            days = plan::finished_on(days, day);
        }
        let sent = settings::get(&format!("sent.{}", book.document)).and_then(|s| Sent::parse(&s));
        // Nothing further to send, and nothing to finish (or that's settled).
        let finish = finished.filter(|_| !settled(book.document));
        if plan::to_send(&days, sent, 0).is_empty() && finish.is_none() {
            continue;
        }
        // By itself: not the books held back at a review, nor those Pagebound
        // was asked about with the log as it is and had nothing to gain.
        if !review && (held(book.document) || seen(book.document) == stands(&days)) {
            continue;
        }
        let began = sittings.iter().map(|s| s.0).min().unwrap_or(last);
        fresh.push((book, days, sent, began, last, finish));
    }
    if fresh.is_empty() {
        return Ok("Pagebound is up to date".into());
    }

    let Some(session) = session()? else {
        return if review {
            Err("Sign in to Pagebound first (Plugins › Pagebound › Sign In…)".into())
        } else {
            Ok("Not signed in to Pagebound".into())
        };
    };

    let (mut pending, mut unknown, mut problems) = (Vec::new(), 0usize, Vec::new());
    let total = fresh.len() as u32;
    for (i, (book, days, sent, began, last, finish)) in fresh.into_iter().enumerate() {
        ui::status(&format!("Checking {}…", book.title));
        ui::progress(i as u32, total);
        let link = match link_of(book.document) {
            Some(link) => Some(link),
            None if review && last >= today - RECENT_DAYS => find(book)?,
            None => None,
        };
        let (uuid, title) = match link {
            Some(Link::Book { uuid, title }) => (uuid, title),
            Some(Link::Never) => continue,
            None => {
                unknown += 1;
                continue;
            }
        };
        let remote = match session.book(&uuid) {
            Ok(remote) => remote,
            Err(e) => {
                problems.push(format!("{title}: {e}"));
                continue;
            }
        };
        let there = match &remote.shelved {
            // Finished or given up there: the user's word on it stands.
            Some(s) if s.status == "finished" || s.status == "dnf" => {
                see(book.document, &days);
                if finish.is_some() {
                    settle(book.document);
                }
                continue;
            }
            Some(s) => s.progress,
            None => 0,
        };
        let ahead = plan::to_send(&days, sent, there);
        // With nothing further to send, only a book being read there is finished:
        // one that's elsewhere, or nowhere, was put there by hand.
        let reading = remote.shelved.as_ref().is_some_and(|s| s.status == "current");
        let finish = finish.filter(|_| !ahead.is_empty() || reading);
        if ahead.is_empty() && finish.is_none() {
            see(book.document, &days);
        } else {
            pending.push(Pending { document: book.document, title, uuid, remote, began, days: ahead, finish });
        }
    }

    // Finished books left as they are on Pagebound, for a review to finish.
    let mut waiting = 0usize;
    let each = if review {
        match ask(&pending, unknown)? {
            Some((picked, each)) => {
                let mut i = 0u32;
                pending.retain(|_| {
                    i += 1;
                    picked.contains(&(i - 1))
                });
                each
            }
            None => return Ok("Nothing sent to Pagebound".into()),
        }
    } else {
        // By itself: not the books the user held back at a review, and no
        // book is finished until one has been at a review.
        pending.retain(|book| !held(book.document));
        if !finishes() {
            for book in &mut pending {
                waiting += usize::from(book.finish.take().is_some());
            }
            pending.retain(|book| !book.days.is_empty());
        }
        settings::get("each-day").as_deref() == Some("yes")
    };
    if review && pending.iter().any(|book| book.finish.is_some()) {
        settings::set("finishes", "yes")?;
    }

    let (mut sent_days, mut sent_books, mut finished_books) = (0usize, 0usize, 0usize);
    for (i, book) in pending.iter().enumerate() {
        ui::status(&format!("Sending {}…", book.title));
        ui::progress(i as u32, pending.len() as u32);
        match send_book(&session, book, each, today) {
            Ok((days, finished)) => {
                sent_days += days;
                sent_books += usize::from(days > 0);
                finished_books += usize::from(finished);
            }
            Err(e) => problems.push(format!("{}: {e}", book.title)),
        }
    }
    for p in &problems {
        log::error(p);
    }
    if sent_books + finished_books == 0 && !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    let mut summary = match (sent_books, each) {
        (0, _) if finished_books == 1 => "Marked 1 book finished on Pagebound".to_owned(),
        (0, _) if finished_books > 1 => format!("Marked {finished_books} books finished on Pagebound"),
        (0, _) => "Pagebound is up to date".to_owned(),
        (1, false) => "Sent 1 book's progress to Pagebound".to_owned(),
        (n, false) => format!("Sent {n} books' progress to Pagebound"),
        (n, true) => {
            format!("Sent {sent_days} days of reading in {n} {} to Pagebound", if n == 1 { "book" } else { "books" })
        }
    };
    if sent_books > 0 && finished_books > 0 {
        summary.push_str(&format!(", and marked {finished_books} finished"));
    }
    if waiting > 0 {
        let books =
            if waiting == 1 { "1 finished book waits".to_owned() } else { format!("{waiting} finished books wait") };
        summary.push_str(&format!("; {books} to be marked finished (Review and Sync…)"));
        log::info(format!("{books} for Review and Sync… to be marked finished"));
    }
    if !problems.is_empty() {
        summary.push_str(&format!("; {} failed (see the plugin's log)", problems.len()));
    }
    if unknown > 0 && !review {
        summary.push_str(&format!("; {unknown} not matched to Pagebound yet (Review and Sync…)"));
    }
    Ok(summary)
}

/// Show what would be sent and ask which books (their places in
/// `pending`) and how: every day (true) or only where each book stands
/// now (false). None for nothing.
fn ask(pending: &[Pending], unknown: usize) -> Result<Option<(Vec<u32>, bool)>, String> {
    settings::set("reviewed", "yes")?;
    if pending.is_empty() {
        let nothing = if unknown > 0 {
            "Nothing to send: the books with new reading aren't matched to Pagebound."
        } else {
            "Pagebound already has everything."
        };
        ui::ask(nothing, &["OK".to_owned()]);
        return Ok(None);
    }
    // Which books: ticked unless held back before, or read to the end
    // without being on a shelf there (it would land in Currently Reading).
    let rows: Vec<SelectItem> = pending
        .iter()
        .map(|book| {
            let days: Vec<String> =
                book.days.iter().map(|d| format!("{} {}%", plan::short_date(d.day), d.percent.floor())).collect();
            let unshelved = book.remote.shelved.is_none();
            let note = match (&book.remote.shelved, book.finish) {
                (None, Some(day)) => format!("Adds it, finished {}", plan::short_date(day)),
                (_, Some(day)) => format!("Marks finished {}", plan::short_date(day)),
                (None, None) => "Adds to Currently Reading".to_owned(),
                (Some(s), None) if s.status != "current" || s.reading.is_none() => {
                    "Moves to Currently Reading".to_owned()
                }
                (Some(_), None) => String::new(),
            };
            let read = book.days.last().is_some_and(|d| d.percent >= 99.0);
            SelectItem {
                subtitle: if days.is_empty() { "Pagebound has it at the end".to_owned() } else { days.join(" · ") },
                note,
                selected: !held(book.document) && !(unshelved && read),
                ..ui::item(book.title.clone())
            }
        })
        .collect();
    let question = "New reading to send to Pagebound. Books left unticked are held back, from Sync Now too, \
                    until you tick them here.";
    let Some(picked) = ui::select(question, &rows, true) else { return Ok(None) };
    for (i, book) in pending.iter().enumerate() {
        let key = format!("hold.{}", book.document);
        if picked.contains(&(i as u32)) { settings::remove(&key) } else { settings::set(&key, "yes")? }
    }
    if picked.is_empty() {
        return Ok(None);
    }
    let several = picked.iter().any(|i| pending[*i as usize].days.len() > 1);
    let each = if several {
        let text = "Each day sends an update for every day listed, dated that day. Latest only sends where each \
                    book stands now, dated the day it was last read; the days before it can't be sent afterwards.";
        let Some(choice) = ui::ask(text, &["Send Each Day".to_owned(), "Send Latest Only".to_owned()]) else {
            return Ok(None);
        };
        // What Sync Now, run by itself, does from here on.
        settings::set("each-day", if choice == 0 { "yes" } else { "no" })?;
        choice == 0
    } else {
        false
    };
    Ok(Some((picked, each)))
}

/// Whether the user left a book unticked at the last review.
fn held(document: u64) -> bool {
    settings::get(&format!("hold.{document}")).is_some()
}

/// Send a book's days, oldest first, and then finish it where that's
/// wanted; how many days went, and whether it was finished. What's sent is
/// remembered day by day, so a failure partway doesn't send a day twice.
fn send_book(session: &Session, book: &Pending, each: bool, today: i64) -> Result<(usize, bool), String> {
    let mut remote = book.remote.clone();
    let reading = remote.shelved.as_ref().is_some_and(|s| s.status == "current" && s.reading.is_some());
    if !reading {
        match &remote.shelved {
            None => session.done(
                "POST",
                "/api/v1/user_books",
                &plan::start_reading(&remote.id, book.began, today),
                "Adding it to Currently Reading",
            )?,
            Some(s) => session.done(
                "PUT",
                &format!("/api/v1/user_books/{}", plan::encode(&s.key)),
                &plan::resume_reading(s, book.began, today),
                "Moving it to Currently Reading",
            )?,
        };
        remote = session.book(&book.uuid)?;
    }
    let shelved =
        remote.shelved.as_ref().filter(|s| s.reading.is_some()).ok_or("Pagebound has no reading in progress for it")?;
    let length = shelved.pages.or(remote.pages);
    let days = book.days(each);
    for (i, day) in days.iter().enumerate() {
        // Only where the book stands now goes to the feed.
        let quiet = i + 1 < days.len();
        session.done(
            "POST",
            "/api/v1/reading_updates",
            &plan::progress_update(shelved, length, *day, quiet),
            &format!("Sending {}", plan::short_date(day.day)),
        )?;
        settings::set(
            &format!("sent.{}", book.document),
            &Sent { day: day.day, percent: day.percent.floor() as u32 }.write(),
        )?;
    }
    let Some(finished) = book.finish else { return Ok((days.len(), false)) };
    // As Pagebound has it now: reaching the end may have finished it there already.
    let remote = if days.is_empty() { remote } else { session.book(&book.uuid)? };
    let shelved = remote.shelved.as_ref().ok_or("Pagebound doesn't have it on a shelf")?;
    let moved = shelved.status != "finished";
    if moved {
        session.done(
            "PUT",
            &format!("/api/v1/user_books/{}", plan::encode(&shelved.key)),
            &plan::finish_reading(shelved, book.began, today, finished),
            "Marking it finished",
        )?;
    }
    settle(book.document);
    Ok((days.len(), moved))
}

magnitide_plugin_sdk::export_library_action!(Pagebound);
