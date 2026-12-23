// The reading log: when books were read and for how long, as e-readers
// recorded it (KOReader, Kobalt, Kobo's own software; see reading_log.rs). Rust hands
// over every session; the totals here are worked out in the local time zone,
// so a day is the reader's own day.

import { createEffect, createMemo, createRoot, createSignal, on } from 'solid-js';

import {
  api,
  errorMessage,
  type LoggedBook,
  onReadingLogChanged,
  type ReadingLogData,
  type ReadingSession,
} from './api';
import { editRevision, library } from './library';
import { toast } from './toast';
import { plural } from './writeback';

const EMPTY: ReadingLogData = { books: [], sessions: [] };

const [log, setLog] = createSignal<ReadingLogData>(EMPTY);
export { log as readingLog };

/** The reading log window. */
export const [logOpen, setLogOpen] = createSignal(false);

let seq = 0;

export async function refreshReadingLog(): Promise<void> {
  const mine = ++seq;
  try {
    const data = await api.readingLog();
    if (mine === seq) setLog(data);
  } catch (err) {
    console.warn('reading log:', errorMessage(err));
  }
}

/** Follow the log: fetched when the library changes (its books are matched to it), and as devices bring more. */
export function watchReadingLog(): void {
  void onReadingLogChanged(() => void refreshReadingLog());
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

const derived = createRoot(() =>
  createMemo(() => {
    const { books, sessions } = log();
    const byId = new Map(books.map((b) => [b.id, b]));
    const totals = new Map<number, BookTotals & { on: Set<string> }>();
    const days = new Map<string, Map<number, DayEntry>>();
    for (const s of sessions) {
      const book = byId.get(s.document);
      if (!book) continue;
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
    return { totals: totals as Map<number, BookTotals>, days: list };
  }),
);

/** Library book id → its reading in the log. */
export const logTotals = () => derived().totals;
/** Every day with reading, newest first. */
export const logDays = () => derived().days;

/** "6h 20m read over 9 days", for a book's details. */
export function totalsLine(t: BookTotals): string {
  return `${duration(t.secs)} read over ${plural(t.days, 'day', 'days')}`;
}

/** Pick KOReader's statistics file, Kobalt's database or Kobo's and take it into the log. */
export async function importStatisticsFile(): Promise<void> {
  const path = await api.chooseStatisticsFile();
  if (!path) return;
  try {
    const r = await api.importReadingStatistics(path);
    await refreshReadingLog();
    if (!r.sessions) toast('That file has no reading in it yet.');
    else if (!r.added) toast('Nothing new: the log already has all of it.');
    else
      toast(`Added ${plural(r.added, 'reading session', 'reading sessions')} from ${plural(r.books, 'book', 'books')}`);
  } catch (err) {
    toast(errorMessage(err), { error: true });
  }
}

export type { ReadingSession };
