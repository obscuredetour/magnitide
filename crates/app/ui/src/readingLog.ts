// The reading log: when books were read and for how long, as e-readers
// recorded it (KOReader, Kobalt, Kobo's own software; see reading_log.rs). Rust hands
// over every session; the totals here are worked out in the local time zone,
// so a day is the reader's own day.

import { batch, createEffect, createMemo, createRoot, createSignal, on } from 'solid-js';

import {
  api,
  errorMessage,
  type Highlight,
  type LoggedBook,
  onReadingLogChanged,
  type Reader,
  type ReadStatus,
  type ReadingLogData,
  type ReadingSession,
} from './api';
import { editRevision, library, query, refresh } from './library';
import { toast } from './toast';
import { plural } from './writeback';

const EMPTY: ReadingLogData = { books: [], sessions: [] };

/** You, among the log's readers (`LOCAL_READER` in readlog.rs). */
export const LOCAL_READER = 1;

/**
 * The log is kept reader by reader. Yours is what the library's own views
 * show (a book's reading in its details); the Reading page shows yours too,
 * unless it's been turned to someone else's, which is then held beside it.
 */
const [mine, setMine] = createSignal<ReadingLogData>(EMPTY);
const [theirs, setTheirs] = createSignal<ReadingLogData>(EMPTY);

/** The passages you marked in your books and what you wrote about them, each book's in the order they come in it. */
const [marked, setMarked] = createSignal<Highlight[]>([]);
/** And someone else's, while the Reading page shows their log. */
const [theirMarked, setTheirMarked] = createSignal<Highlight[]>([]);

/** Everyone the log keeps reading for: you first (see Settings › Library Server). */
const [readers, setReaders] = createSignal<Reader[]>([]);
export { readers };

/** Whose reading the Reading page shows. */
const [logReader, setLogReader] = createSignal(LOCAL_READER);
export { logReader };

/** The log the Reading page shows. */
export const readingLog = () => (logReader() === LOCAL_READER ? mine() : theirs());

/** What to call a reader: "You", or the name they sign in with. */
export const readerLabel = (r: Reader) => (r.id === LOCAL_READER ? 'You' : r.name);

/** The year the Reading page shows. */
export const [logYear, setLogYear] = createSignal(new Date().getFullYear());

let seq = 0;

export async function refreshReadingLog(): Promise<void> {
  const run = ++seq;
  try {
    const everyone = await api.readers();
    // Someone removed in Settings is no longer there to show.
    const whose = everyone.some((r) => r.id === logReader()) ? logReader() : LOCAL_READER;
    const [yours, others, passages, theirPassages] = await Promise.all([
      api.readingLog(),
      whose === LOCAL_READER ? EMPTY : api.readingLog(whose),
      api.highlights(),
      whose === LOCAL_READER ? [] : api.highlights(whose),
    ]);
    if (run !== seq) return;
    batch(() => {
      setReaders(everyone);
      setLogReader(whose);
      setMine(yours);
      setTheirs(others);
      setMarked(passages);
      setTheirMarked(theirPassages);
    });
  } catch (err) {
    console.warn('reading log:', errorMessage(err));
  }
}

/** Turn the Reading page to a reader's log. */
export function showReader(reader: number): void {
  batch(() => {
    setLogReader(reader);
    // Not the last reader's under this one's name while theirs is fetched.
    setTheirs(EMPTY);
    setTheirMarked([]);
  });
  void refreshReadingLog();
}

/** Follow the log: fetched when the library changes (its books are matched to it), and as devices bring more. */
export function watchReadingLog(): void {
  void onReadingLogChanged(() => {
    void refreshReadingLog();
    // A list narrowed by what's highlighted is narrowed by the log.
    if (/(^|[\s-])highlights?:/i.test(query())) void refresh();
  });
  createRoot(() => {
    createEffect(on([library, editRevision], () => void refreshReadingLog()));
  });
}

/** The local day a moment (seconds since the epoch) falls on, as "2026-12-23". */
export function dayOf(secs: number): string {
  const d = new Date(secs * 1000);
  const two = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
}

/** "6h 20m", "45m", "under a minute". */
export function duration(secs: number): string {
  const minutes = Math.round(secs / 60);
  if (minutes < 1) return 'under a minute';
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  if (!h) return `${m}m`;
  return m ? `${h}h ${m}m` : `${h}h`;
}

/** What the log says about one book. */
export type BookTotals = { secs: number; days: number; sessions: number; lastAt: number };

/** A book's reading on one day. */
export type DayEntry = { book: LoggedBook; secs: number; pages: number; sessions: number };
export type Day = { day: string; secs: number; entries: DayEntry[] };

/** A book the log has, by its own name there (in the open library or not), and all its reading. */
export type LoggedReading = {
  book: LoggedBook;
  secs: number;
  /** When it was last read (seconds since the epoch), and on what. */
  lastAt: number;
  device: string | null;
  /** 0–1 where its last session ended, from a reader that says. */
  endProgress: number | null;
};

/** A log's totals: by library book, by day, and by book as the log names it. */
function derive({ books, sessions }: ReadingLogData) {
  const byId = new Map(books.map((b) => [b.id, b]));
  const totals = new Map<number, BookTotals & { on: Set<string> }>();
  const days = new Map<string, Map<number, DayEntry>>();
  const readings = new Map<number, LoggedReading>();
  for (const s of sessions) {
    const book = byId.get(s.document);
    if (!book) continue;
    // Sessions come oldest first, so the last one seen is the latest.
    const r = readings.get(book.id) ?? { book, secs: 0, lastAt: 0, device: null, endProgress: null };
    r.secs += s.activeSecs;
    if (s.ended >= r.lastAt) {
      r.lastAt = s.ended;
      r.device = s.device;
      r.endProgress = s.endProgress ?? r.endProgress;
    }
    readings.set(book.id, r);
    // A sitting counts for the day it started on, past midnight too.
    const day = dayOf(s.started);
    if (book.bookId != null) {
      const t = totals.get(book.bookId) ?? { secs: 0, days: 0, sessions: 0, lastAt: 0, on: new Set<string>() };
      t.secs += s.activeSecs;
      t.sessions += 1;
      t.lastAt = Math.max(t.lastAt, s.ended);
      t.on.add(day);
      t.days = t.on.size;
      totals.set(book.bookId, t);
    }
    const entries = days.get(day) ?? new Map<number, DayEntry>();
    const e = entries.get(book.id) ?? { book, secs: 0, pages: 0, sessions: 0 };
    e.secs += s.activeSecs;
    e.pages += s.pages;
    e.sessions += 1;
    entries.set(book.id, e);
    days.set(day, entries);
  }
  const list: Day[] = [...days]
    .map(([day, entries]) => {
      const sorted = [...entries.values()].sort((a, b) => b.secs - a.secs);
      return { day, secs: sorted.reduce((n, e) => n + e.secs, 0), entries: sorted };
    })
    .sort((a, b) => (a.day < b.day ? 1 : -1));
  return { totals: totals as Map<number, BookTotals>, days: list, readings: [...readings.values()] };
}

const [own, derived] = createRoot(() => {
  const own = createMemo(() => derive(mine()));
  // Yours once, while the page shows yours.
  return [own, createMemo(() => (logReader() === LOCAL_READER ? own() : derive(theirs())))] as const;
});

/** Library book id → your reading of it in the log. */
export const logTotals = () => own().totals;
/** Every day you read on, newest first: for the library's own views. */
export const ownDays = () => own().days;
/** Every book your log has, with all its reading: for the library's own views. */
export const ownReadings = () => own().readings;
/** Every day with reading in the log the Reading page shows, newest first. */
export const logDays = () => derived().days;
/** Every book in the log the Reading page shows, with all its reading. */
export const logReadings = () => derived().readings;

/** The day `n` days after `day` (before it, if negative). */
export function addDays(day: string, n: number): string {
  const d = new Date(`${day}T12:00:00`);
  d.setDate(d.getDate() + n);
  return dayOf(d.getTime() / 1000);
}

export const today = () => dayOf(Date.now() / 1000);

/**
 * Days read in a row: up to today (or yesterday, while today has nothing
 * yet), and the longest there has been. A day counts once its reader has
 * been connected, so a run can look broken until then.
 */
export function streaks(days: Day[], now = today()): { current: number; best: number } {
  const read = new Set(days.map((d) => d.day));
  let current = 0;
  for (let day = read.has(now) ? now : addDays(now, -1); read.has(day); day = addDays(day, -1)) current++;
  let best = 0;
  for (const day of read) {
    // Only from the first day of a run.
    if (read.has(addDays(day, -1))) continue;
    let run = 1;
    while (read.has(addDays(day, run))) run++;
    best = Math.max(best, run);
  }
  return { current, best };
}

/** A year's reading: its time, the days with any, and the books opened. */
export function yearTotals(days: Day[], year: number): { secs: number; days: number; books: number } {
  const inYear = days.filter((d) => d.day.startsWith(`${year}-`));
  const books = new Set(inYear.flatMap((d) => d.entries.map((e) => e.book.id)));
  return { secs: inYear.reduce((n, d) => n + d.secs, 0), days: inYear.length, books: books.size };
}

/** A book's reading in a year: its time and the days it was read on. */
export type YearBook = { book: LoggedBook; secs: number; days: number };

/** The books read in a year, the most read first. */
export function yearBooks(days: Day[], year: number): YearBook[] {
  const books = new Map<number, YearBook>();
  for (const d of days) {
    if (!d.day.startsWith(`${year}-`)) continue;
    for (const e of d.entries) {
      const b = books.get(e.book.id) ?? { book: e.book, secs: 0, days: 0 };
      b.secs += e.secs;
      b.days += 1;
      books.set(e.book.id, b);
    }
  }
  return [...books.values()].sort((a, b) => b.secs - a.secs);
}

/** The most a book was read in two days running: when, and whether both days had any. */
export type Binge = { book: LoggedBook; secs: number; day: string; twoDays: boolean };

/**
 * Each book's biggest two days running that start in a year, the biggest
 * first: the books that couldn't be put down.
 */
export function binges(days: Day[], year: number): Binge[] {
  // Book → day → seconds, over every year: a pair can run into January.
  const read = new Map<number, { book: LoggedBook; on: Map<string, number> }>();
  for (const d of days) {
    for (const e of d.entries) {
      const b = read.get(e.book.id) ?? { book: e.book, on: new Map<string, number>() };
      b.on.set(d.day, e.secs);
      read.set(e.book.id, b);
    }
  }
  const best: Binge[] = [];
  for (const { book, on } of read.values()) {
    let top: Binge | null = null;
    for (const [day, secs] of on) {
      if (!day.startsWith(`${year}-`)) continue;
      const next = on.get(addDays(day, 1)) ?? 0;
      if (!top || secs + next > top.secs) top = { book, secs: secs + next, day, twoDays: next > 0 };
    }
    if (top) best.push(top);
  }
  return best.sort((a, b) => b.secs - a.secs);
}

/** When in the week a year's reading happened: seconds by weekday (Monday first) and hour of the day. */
export type Rhythm = {
  hours: number[][];
  /** The three hours running with the most reading (the first of them), and the weekday with the most; null with none. */
  peak: { hour: number; weekday: number } | null;
};

/**
 * A year's reading by weekday and hour, in the local time zone. A sitting
 * that runs across hours gives each its share of the time actually read.
 */
export function rhythm(sessions: ReadingSession[], year: number): Rhythm {
  const hours = Array.from({ length: 7 }, () => new Array<number>(24).fill(0));
  for (const s of sessions) {
    if (new Date(s.started * 1000).getFullYear() !== year || s.activeSecs <= 0) continue;
    // A sitting left open for days says nothing of when: its start has it all.
    const span = s.ended - s.started;
    if (span <= 0 || span > 86_400) {
      const at = new Date(s.started * 1000);
      hours[(at.getDay() + 6) % 7]![at.getHours()]! += s.activeSecs;
      continue;
    }
    for (let from = s.started; from < s.ended;) {
      const at = new Date(from * 1000);
      const next = new Date(at.getFullYear(), at.getMonth(), at.getDate(), at.getHours() + 1).getTime() / 1000;
      const to = Math.min(s.ended, next > from ? next : from + 3600);
      hours[(at.getDay() + 6) % 7]![at.getHours()]! += (s.activeSecs * (to - from)) / span;
      from = to;
    }
  }
  const byHour = Array.from({ length: 24 }, (_, h) => hours.reduce((n, day) => n + day[h]!, 0));
  const byDay = hours.map((day) => day.reduce((n, secs) => n + secs, 0));
  if (!byDay.some((secs) => secs > 0)) return { hours, peak: null };
  // Three hours running, round midnight too.
  const window = (h: number) => byHour[h]! + byHour[(h + 1) % 24]! + byHour[(h + 2) % 24]!;
  let hour = 0;
  for (let h = 1; h < 24; h++) if (window(h) > window(hour)) hour = h;
  return { hours, peak: { hour, weekday: byDay.indexOf(Math.max(...byDay)) } };
}

/** The years the log covers, through this one, newest first. */
export function logYears(days: Day[]): number[] {
  const now = new Date().getFullYear();
  const first = Math.min(now, Number(days.at(-1)?.day.slice(0, 4) ?? now));
  return Array.from({ length: now - first + 1 }, (_, i) => now - i);
}

/** The last seven days, oldest first, with what was read on each. */
export function lastWeek(days: Day[], now = today()): { day: string; secs: number }[] {
  const read = new Map(days.map((d) => [d.day, d.secs]));
  return Array.from({ length: 7 }, (_, i) => addDays(now, i - 6)).map((day) => ({ day, secs: read.get(day) ?? 0 }));
}

/** How long ago a book still counts as being read (days). */
const CURRENT = 30;

/** How far through (0–1) a book is nearly all read, and how long untouched (days) before that looks like finished. */
const NEARLY_ALL = 0.95;
const LEFT_ALONE = 3;

/** The last second of a local day ("2026-12-20"), as seconds since the epoch. */
const endOfDay = (day: string) => Math.floor(new Date(`${day}T23:59:59`).getTime() / 1000);

/**
 * Say a logged book was finished on `day` (a local day), whatever its
 * e-reader says: one left just short of its end never tells. Or with no
 * day, take that back, and it's as the e-reader says again. Returns
 * whether it was done.
 */
export async function sayFinished(book: LoggedBook, day: string | null): Promise<boolean> {
  try {
    await api.sayFinished(book.id, day ? endOfDay(day) : null);
    await refreshReadingLog();
    return true;
  } catch (err) {
    toast(errorMessage(err), { error: true });
    return false;
  }
}

/** A book finished: when, and all the time it was given. */
export type FinishedBook = { book: LoggedBook; at: number; secs: number };

/**
 * The books finished in a year, the latest first: as their readers say
 * (Kobo's software, and KOReader on a device that's been plugged in). A
 * library book the log has under two names (read on two readers) is one.
 */
export function finishedIn(readings: LoggedReading[], year: number): FinishedBook[] {
  const books = new Map<string, { book: LoggedBook | null; at: number; secs: number }>();
  for (const r of readings) {
    const key = r.book.bookId != null ? `book ${r.book.bookId}` : `logged ${r.book.id}`;
    const b = books.get(key) ?? { book: null, at: 0, secs: 0 };
    // Time on its other reader went to finishing it too.
    b.secs += r.secs;
    if (r.book.finished != null && r.book.finished > b.at) {
      b.book = r.book;
      b.at = r.book.finished;
    }
    books.set(key, b);
  }
  return [...books.values()]
    .flatMap(({ book, at, secs }) => (book && new Date(at * 1000).getFullYear() === year ? [{ book, at, secs }] : []))
    .sort((a, b) => b.at - a.at);
}

/** Whether any reader has said a book was finished: without one, how many were isn't known. */
export const anyFinished = (readings: LoggedReading[]) => readings.some((r) => r.book.finished != null);

/**
 * The books being read: read in the last month and not finished or put
 * aside, the latest first. `progress` is 0–1 where anything says: the reader's own percent,
 * else where its last session ended, else `synced` (a position synced
 * through the library server, by library book id).
 */
export function currentlyReading(
  readings: LoggedReading[],
  synced: (bookId: number) => number | null,
  limit = 3,
): (LoggedReading & { progress: number | null; left: number | null; atItsEnd: boolean })[] {
  const now = Date.now() / 1000;
  const since = now - CURRENT * 86_400;
  return readings
    .filter((r) => r.lastAt >= since && r.book.status !== 'finished' && r.book.status !== 'on-hold')
    .map((r) => {
      const progress =
        (r.book.percent != null ? r.book.percent / 100 : null) ??
        r.endProgress ??
        (r.book.bookId != null ? synced(r.book.bookId) : null);
      // The reader's own figure where it has one (Kobo's "hours to go"): it knows its pace.
      // Nearly all of it read and then left alone: finished, as likely as not, before the pages after its end.
      const atItsEnd = progress != null && progress >= NEARLY_ALL && r.lastAt < now - LEFT_ALONE * 86_400;
      return { ...r, progress, left: r.book.leftSecs ?? timeLeft(r.secs, progress), atItsEnd };
    })
    .filter((r) => r.progress == null || r.progress < 1)
    .sort((a, b) => b.lastAt - a.lastAt)
    .slice(0, limit);
}

/**
 * About how long the rest of a book will take (seconds), at the pace of
 * what's been read; null before there's enough of it to go by.
 */
export function timeLeft(secs: number, progress: number | null): number | null {
  if (progress == null || progress < 0.03 || progress >= 1 || secs < 300) return null;
  return (secs / progress) * (1 - progress);
}

/** "6h 20m read over 9 days", for a book's details. */
export function totalsLine(t: BookTotals): string {
  return `${duration(t.secs)} read over ${plural(t.days, 'day', 'days')}`;
}

/** A library book's reading: the days it was read on (oldest first), its time, and about how long is left. */
export type BookReading = {
  days: { day: string; secs: number }[];
  /** The first and last of those days. */
  first: string;
  last: string;
  secs: number;
  longest: number;
  left: number | null;
  /** Where the reader it was last read on says it stands, and when it was last finished (seconds since the epoch). */
  status: ReadStatus | null;
  finished: number | null;
  /** The book as that reader's log has it: the one to say is finished. */
  logged: LoggedBook | null;
};

/**
 * What the log holds of a library book, whichever readers it was read on;
 * null when it holds nothing. `synced` is how far through it is, where
 * that's known from elsewhere (a position synced through the library server).
 */
export function bookReading(
  days: Day[],
  readings: LoggedReading[],
  bookId: number,
  synced: number | null,
): BookReading | null {
  const on = new Map<string, number>();
  for (const d of days) {
    for (const e of d.entries) {
      if (e.book.bookId === bookId) on.set(d.day, (on.get(d.day) ?? 0) + e.secs);
    }
  }
  if (!on.size) return null;
  const read = [...on].map(([day, secs]) => ({ day, secs })).sort((a, b) => (a.day < b.day ? -1 : 1));
  const secs = read.reduce((n, d) => n + d.secs, 0);
  // The reader it was last read on says how far, where it stands and how long is left.
  const logged = readings.filter((r) => r.book.bookId === bookId).sort((a, b) => b.lastAt - a.lastAt);
  const latest = logged[0];
  const status = latest?.book.status ?? null;
  const progress = (latest?.book.percent != null ? latest.book.percent / 100 : null) ?? latest?.endProgress ?? synced;
  const done = status === 'finished' || (progress != null && progress >= 1);
  return {
    days: read,
    first: read[0]?.day ?? '',
    last: read[read.length - 1]?.day ?? '',
    secs,
    longest: Math.max(...read.map((d) => d.secs)),
    left: done ? null : (latest?.book.leftSecs ?? timeLeft(secs, progress)),
    status,
    // Whichever reader it was finished on last.
    finished: logged.reduce<number | null>((at, r) => Math.max(at ?? 0, r.book.finished ?? 0) || null, null),
    logged: latest?.book ?? null,
  };
}

/**
 * Pick KOReader's statistics file, Kobalt's database or Kobo's and take it
 * into the log the Reading page shows: the way in for another reader's
 * device, since one plugged in is taken to be yours.
 */
export async function importStatisticsFile(): Promise<void> {
  const reader = logReader();
  const path = await api.chooseStatisticsFile();
  if (!path) return;
  try {
    const r = await api.importReadingStatistics(path, reader);
    await refreshReadingLog();
    if (!r.sessions) toast('That file has no reading in it yet.');
    else if (!r.added) toast('Nothing new: the log already has all of it.');
    else
      toast(`Added ${plural(r.added, 'reading session', 'reading sessions')} from ${plural(r.books, 'book', 'books')}`);
  } catch (err) {
    toast(errorMessage(err), { error: true });
  }
}

/**
 * The passages you marked in a library book, in the order they come in it,
 * whichever e-readers they were made on (each keeps the book as its own in
 * the log). Those with no place known come last, oldest first.
 */
export function bookHighlights(books: LoggedBook[], all: Highlight[], bookId: number): Highlight[] {
  const documents = new Set(books.filter((b) => b.bookId === bookId).map((b) => b.id));
  if (!documents.size) return [];
  const found = all.filter((h) => documents.has(h.document));
  // One e-reader's are in order already.
  if (documents.size > 1) {
    found.sort(
      (a, b) => (a.position ?? Infinity) - (b.position ?? Infinity) || (a.made ?? 0) - (b.made ?? 0) || a.id - b.id,
    );
  }
  return found;
}

/** How many of the open library's books you've marked passages in: what `highlights:` finds. */
export function highlightedBooks(): number {
  const marked_in = new Set(marked().map((h) => h.document));
  return new Set(mine().books.flatMap((b) => (b.bookId != null && marked_in.has(b.id) ? [b.bookId] : []))).size;
}

/** Your highlights in a library book (see `bookHighlights`). */
export const highlightsOf = (bookId: number) => bookHighlights(mine().books, marked(), bookId);

export type RecentHighlight = { highlight: Highlight; book: LoggedBook };

/**
 * The passages marked last, the newest first, each with the book it's in.
 * One made while its e-reader's clock was unset has no time to go by, and
 * is left out.
 */
export function recentHighlights(books: LoggedBook[], all: Highlight[], count: number): RecentHighlight[] {
  const byId = new Map(books.map((b) => [b.id, b]));
  return all
    .filter((h) => h.made != null && byId.has(h.document))
    .sort((a, b) => b.made! - a.made! || b.id - a.id)
    .slice(0, count)
    .map((highlight) => ({ highlight, book: byId.get(highlight.document)! }));
}

/** The passages marked last in the log the Reading page shows (see `recentHighlights`). */
export const logRecentHighlights = (count: number) =>
  recentHighlights(readingLog().books, logReader() === LOCAL_READER ? marked() : theirMarked(), count);

/**
 * A passage as it's shown: an e-reader hands over a stretch of several
 * paragraphs with the empty lines of the page between them, sometimes two
 * or three deep, and one is enough.
 */
export const passageText = (text: string) => text.replace(/[ \t]+\n/g, '\n').replace(/\n{3,}/g, '\n\n');

/**
 * A book's highlights as Markdown, to paste into notes: its title and
 * authors, then each passage as a quotation under its chapter's heading,
 * with what was written about it beneath.
 */
export function highlightsMarkdown(title: string, authors: string[], highlights: Highlight[]): string {
  const lines = [`# ${title}`];
  if (authors.length) lines.push('', authors.join(', '));
  let chapter: string | null = null;
  for (const h of highlights) {
    if (h.chapter && h.chapter !== chapter) {
      chapter = h.chapter;
      lines.push('', `## ${chapter}`);
    }
    if (h.text)
      lines.push(
        '',
        ...passageText(h.text)
          .split('\n')
          .map((line) => `> ${line}`.trimEnd()),
      );
    if (h.note) lines.push('', h.note);
  }
  return `${lines.join('\n')}\n`;
}

export type { Highlight, ReadingSession };
