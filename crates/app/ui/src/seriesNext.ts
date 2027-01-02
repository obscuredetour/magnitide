import type { BookRow } from './api';

/** What a series holds already, and the number that comes after its last book. */
export type SeriesNext = { name: string; books: number; number: number };

/** Names that are the same series (as the library sees them). */
export const sameSeries = (a: string | null | undefined, b: string | null | undefined) =>
  (a ?? '').trim().toLowerCase() === (b ?? '').trim().toLowerCase();

/**
 * From the library's rows, leaving out the books being numbered. The number
 * is the one after the highest, as calibre gives it: 9 after 8, and after 8.5.
 */
export function nextAfter(name: string, rows: readonly BookRow[], except: readonly number[]): SeriesNext {
  const others = rows.filter((r) => sameSeries(r.series, name) && !except.includes(r.id));
  // An omnibus shows as a range ("1–3"): its last book counts.
  const numbers = others.flatMap((r) => (r.seriesIndex ?? '').match(/\d+(\.\d+)?/g) ?? []).map(Number);
  return { name, books: others.length, number: numbers.length ? Math.floor(Math.max(...numbers)) + 1 : 1 };
}
