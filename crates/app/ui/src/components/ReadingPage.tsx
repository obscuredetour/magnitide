import { createMemo, createResource, createSignal, For, type JSX, Show } from 'solid-js';

import { api, type LoggedBook } from '../api';
import { secondaryButton, smallButton } from '../buttons';
import { editRevision, items, library, setDetailsOpen, setSelectedId } from '../library';
import { percent, progressOf, readingOf } from '../reading';
import {
  anyFinished,
  type Binge,
  binges,
  type YearBook,
  yearBooks,
  currentlyReading,
  type Day,
  dayOf,
  duration,
  type FinishedBook,
  finishedIn,
  lastWeek,
  LOCAL_READER,
  logDays,
  logReader,
  logReadings,
  logRecentHighlights,
  logYear,
  passageText,
  readers,
  readingLog,
  rhythm,
  sayFinished,
  streaks,
  today,
  yearTotals,
} from '../readingLog';
import { toast } from '../toast';
import { setPage } from '../view';
import { plural } from '../writeback';
import { Cover } from './Cover';
import { ScrollLine } from './ScrollLine';

/** Days listed before "Show Earlier". */
const PAGE = 30;

const dayLabel = (day: string, opts: Intl.DateTimeFormatOptions) =>
  new Date(`${day}T12:00:00`).toLocaleDateString(undefined, opts);

/** How strongly a day shows in the grid: 0 (nothing read) to 4. */
function level(secs: number): number {
  if (secs <= 0) return 0;
  const minutes = secs / 60;
  return minutes < 15 ? 1 : minutes < 45 ? 2 : minutes < 90 ? 3 : 4;
}

const SHADES = ['bg-element', 'bg-accent/30', 'bg-accent/50', 'bg-accent/75', 'bg-accent'];

const card = 'rounded-card border border-line bg-panel p-4';
const cardTitle = 'mb-3 text-xs font-semibold text-muted';

/** Back to the library, with the book's details open. */
function showBook(bookId: number): void {
  setSelectedId(bookId);
  setDetailsOpen(true);
  setPage('library');
}

/** A book's title: a way back to it in the library, when it's one of its books. */
function Title(props: { bookId: number | null; title: string }) {
  return (
    <Show when={props.bookId} fallback={<span>{props.title || 'Untitled'}</span>}>
      {(id) => (
        <button
          class="cursor-pointer text-left hover:text-link hover:underline"
          title="Show in the library"
          onClick={() => showBook(id())}
        >
          {props.title || 'Untitled'}
        </button>
      )}
    </Show>
  );
}

/** A logged book's cover, small; a plain block when the open library doesn't have the book. */
function Thumb(props: { book: LoggedBook; class: string }) {
  return (
    <div class={`relative flex-none overflow-hidden rounded-[2px] bg-element ${props.class}`}>
      <Show when={props.book.bookId}>
        {(id) => (
          <Cover
            id={id()}
            title={props.book.title}
            authors={props.book.authors.join(', ')}
            hasCover={items().find((b) => b.id === id())?.hasCover ?? true}
            size="thumb"
            compact
          />
        )}
      </Show>
    </div>
  );
}

/** "today", "yesterday", or the date. */
function when(secs: number): string {
  const day = dayOf(secs);
  if (day === today()) return 'today';
  if (day === dayOf(Date.now() / 1000 - 86_400)) return 'yesterday';
  return dayLabel(day, { day: 'numeric', month: 'short' });
}

/** "today", "yesterday" or "on 20 Dec", after "finished". */
function finishedWhen(secs: number): string {
  const day = when(secs);
  return day === 'today' || day === 'yesterday' ? day : `on ${day}`;
}

/** Say a book was finished the last day it was read. */
async function markFinished(book: LoggedBook, lastAt: number): Promise<void> {
  if (await sayFinished(book, dayOf(lastAt))) {
    toast(`Marked ${book.title || 'the book'} as finished ${finishedWhen(lastAt)}`);
  }
}

/** The books being read: how far, for how long, and about how long is left. */
function CurrentlyReading() {
  // A position synced through the library server is yours: it says nothing of how far someone else is.
  const synced = (id: number) => (logReader() === LOCAL_READER ? progressOf(readingOf().get(id)) : null);
  const books = createMemo(() => currentlyReading(logReadings(), synced));
  return (
    <section class={`${card} min-w-0`}>
      <h3 class={cardTitle}>Currently Reading</h3>
      <Show
        when={books().length}
        fallback={<p class="text-sm text-muted">Nothing read in the last month that isn’t finished.</p>}
      >
        <ul class="space-y-4">
          <For each={books()}>
            {(r) => {
              const row = () => items().find((b) => b.id === r.book.bookId);
              return (
                <li class="group flex gap-3">
                  <div class="relative h-[72px] w-12 flex-none overflow-hidden rounded-inset bg-element">
                    <Show when={r.book.bookId}>
                      {(id) => (
                        <Cover
                          id={id()}
                          title={r.book.title}
                          authors={r.book.authors.join(', ')}
                          hasCover={row()?.hasCover ?? true}
                          size="thumb"
                          compact
                        />
                      )}
                    </Show>
                  </div>
                  <div class="min-w-0 flex-1">
                    <div class="flex items-start gap-2">
                      <div class="min-w-0 flex-1">
                        <p class="truncate text-sm font-semibold">
                          <Title bookId={r.book.bookId} title={r.book.title} />
                        </p>
                        <p class="truncate text-xs text-muted">{r.book.authors.join(', ')}</p>
                      </div>
                      {/* Its e-reader doesn't know: a book is often left just short of its
                          end, before the pages after it. Offered outright for one that
                          looks it; for the rest, when pointed at. */}
                      <button
                        class={`${smallButton} flex-none focus-visible:opacity-100`}
                        classList={{ 'opacity-0 group-hover:opacity-100': !r.atItsEnd }}
                        title={`Finished ${finishedWhen(r.lastAt)}, when it was last read`}
                        onClick={() => markFinished(r.book, r.lastAt)}
                      >
                        Mark as Finished
                      </button>
                    </div>
                    <Show when={r.progress}>
                      {(p) => (
                        <div
                          class="mt-2 h-1.5 overflow-hidden rounded-full bg-line"
                          role="progressbar"
                          aria-valuenow={Math.round(p() * 100)}
                          aria-valuemin={0}
                          aria-valuemax={100}
                        >
                          <div class="h-full rounded-full bg-accent" style={{ width: percent(p()) }} />
                        </div>
                      )}
                    </Show>
                    <p class="mt-1.5 truncate text-xs text-muted tabular-nums">
                      {[
                        r.progress != null ? percent(r.progress) : null,
                        `${duration(r.secs)} so far`,
                        r.left != null ? `about ${duration(r.left)} left` : null,
                        `read ${when(r.lastAt)}${r.device ? ` on ${r.device}` : ''}`,
                      ]
                        .filter(Boolean)
                        .join(' · ')}
                    </p>
                  </div>
                </li>
              );
            }}
          </For>
        </ul>
      </Show>
    </section>
  );
}

/** Passages the Recent Highlights card shows. */
const RECENT = 2;

/**
 * The passages marked last, newest first: each cut short, with what was
 * written about it, and the book and chapter it's in. The book's details
 * have it whole, with the rest of the book's.
 */
function RecentHighlights() {
  const recent = createMemo(() => logRecentHighlights(RECENT));
  /** "today", "yesterday", "20 Dec", or with its year once that isn't this one. */
  const made = (secs: number) => {
    const day = dayOf(secs);
    return day.slice(0, 4) === today().slice(0, 4)
      ? when(secs)
      : dayLabel(day, { day: 'numeric', month: 'short', year: 'numeric' });
  };
  return (
    <Show when={recent().length}>
      <section class={card}>
        <h3 class={cardTitle}>Recent Highlights</h3>
        <ul class="grid gap-x-6 gap-y-5 max-[820px]:grid-cols-1" classList={{ 'grid-cols-2': recent().length > 1 }}>
          <For each={recent()}>
            {(r) => (
              <li class="flex min-w-0 flex-col border-l-2 border-accent/60 pl-3">
                <Show when={r.highlight.text}>
                  <p class="line-clamp-5 font-serif text-sm/[1.6] whitespace-pre-line select-text">
                    {passageText(r.highlight.text)}
                  </p>
                </Show>
                <Show when={r.highlight.note}>
                  {(note) => (
                    <p class="mt-1.5 line-clamp-2 text-xs/[1.5] select-text">
                      <span class="font-semibold">Note</span> {note()}
                    </p>
                  )}
                </Show>
                {/* Under the longer of the two passages, the books line up. */}
                <div class="mt-auto flex items-center gap-2.5 pt-3">
                  <Thumb book={r.book} class="h-9 w-6" />
                  <div class="min-w-0 flex-1">
                    <p class="truncate text-sm">
                      <Title bookId={r.book.bookId} title={r.book.title} />
                    </p>
                    <p class="truncate text-xs text-muted">
                      {[
                        r.highlight.chapter,
                        r.highlight.made != null ? made(r.highlight.made) : '',
                        r.book.bookId == null ? 'not in this library' : '',
                      ]
                        .filter(Boolean)
                        .join(' · ')}
                    </p>
                  </div>
                </div>
              </li>
            )}
          </For>
        </ul>
      </section>
    </Show>
  );
}

function Tile(props: { value: JSX.Element; label: JSX.Element; title?: string }) {
  return (
    <div class="rounded-card bg-element px-4 py-3" title={props.title}>
      <p class="font-serif text-2xl font-semibold tabular-nums">{props.value}</p>
      <p class="mt-0.5 text-xs text-muted">{props.label}</p>
    </div>
  );
}

/** A year, a square a day (weeks across, Monday at the top), darker the more was read. */
function YearGrid(props: { days: Day[]; year: number }) {
  const weeks = createMemo(() => {
    const read = new Map(props.days.map((d) => [d.day, d.secs]));
    const now = today();
    // The Monday of the week the year starts in.
    const start = new Date(props.year, 0, 1, 12);
    start.setDate(start.getDate() - ((start.getDay() + 6) % 7));
    const out: ({ day: string; secs: number } | null)[][] = [];
    for (let w = 0; ; w++) {
      const week = [];
      for (let d = 0; d < 7; d++) {
        const date = new Date(start);
        date.setDate(start.getDate() + w * 7 + d);
        const day = dayOf(date.getTime() / 1000);
        // Only the year's own days, and none still to come.
        week.push(date.getFullYear() === props.year && day <= now ? { day, secs: read.get(day) ?? 0 } : null);
      }
      const monday = new Date(start);
      monday.setDate(start.getDate() + w * 7);
      if (monday.getFullYear() > props.year) break;
      out.push(week);
    }
    return out;
  });
  /** The month's name over the first week that has its first day. */
  const month = (week: ({ day: string } | null)[]) => {
    const first = week.find((c) => c?.day.endsWith('-01'));
    return first ? dayLabel(first.day, { month: 'short' }) : '';
  };

  return (
    <div
      class="grid max-w-[980px] grid-flow-col grid-rows-[16px_repeat(7,auto)] gap-[2px]"
      style={{ 'grid-auto-columns': 'minmax(0, 1fr)' }}
      role="img"
      aria-label={`Reading in ${props.year}, a square for each day`}
    >
      <For each={weeks()}>
        {(week) => (
          <>
            <div class="overflow-visible text-[10px] whitespace-nowrap text-faint">{month(week)}</div>
            <For each={week}>
              {(cell) => (
                <Show when={cell} fallback={<div class="aspect-square" />}>
                  {(c) => (
                    <div
                      class={`aspect-square rounded-[2px] ${SHADES[level(c().secs)]}`}
                      title={`${dayLabel(c().day, { weekday: 'short', day: 'numeric', month: 'long', year: 'numeric' })} · ${
                        c().secs ? duration(c().secs) : 'nothing read'
                      }`}
                    />
                  )}
                </Show>
              )}
            </For>
          </>
        )}
      </For>
    </div>
  );
}

/** The last seven days as bars, today's the strongest. */
function Week() {
  const week = createMemo(() => lastWeek(logDays()));
  const most = () => Math.max(1, ...week().map((d) => d.secs));
  const total = () => week().reduce((n, d) => n + d.secs, 0);
  return (
    <section class={`${card} flex flex-1 flex-col`}>
      <h3 class={cardTitle}>
        Last 7 Days
        <span class="font-normal"> · {total() ? duration(total()) : 'nothing read'}</span>
      </h3>
      <div class="flex min-h-20 flex-1 items-end gap-2">
        <For each={week()}>
          {(d, i) => (
            <div
              class="flex h-full min-w-0 flex-1 flex-col justify-end"
              title={`${dayLabel(d.day, { weekday: 'long', day: 'numeric', month: 'long' })} · ${
                d.secs ? duration(d.secs) : 'nothing read'
              }`}
            >
              <div
                class="rounded-t-inset"
                classList={{ 'bg-accent': i() === 6, 'bg-accent/45': i() !== 6 && d.secs > 0, 'bg-element': !d.secs }}
                style={{ height: d.secs ? `${Math.max(4, (d.secs / most()) * 100)}%` : '2px' }}
              />
            </div>
          )}
        </For>
      </div>
      <div class="mt-1.5 flex gap-2 text-center text-[11px] text-faint">
        <For each={week()}>{(d) => <span class="min-w-0 flex-1">{dayLabel(d.day, { weekday: 'narrow' })}</span>}</For>
      </div>
    </section>
  );
}

/** A weekday's name: 0 is Monday. */
const weekdayName = (weekday: number, form: 'short' | 'long') =>
  new Date(2024, 0, 1 + weekday).toLocaleDateString(undefined, { weekday: form });
/** An hour of the day as the clock says it ("8 PM", "20"). */
const hourName = (hour: number) => new Date(2024, 0, 1, hour % 24).toLocaleTimeString(undefined, { hour: 'numeric' });

/**
 * When in the week the year's reading happens: a dot for each hour of each
 * weekday, bigger and brighter the more was read then, with every weekday's
 * total for the hour as a bar above.
 */
function ReadingRhythm(props: { year: number }) {
  const r = createMemo(() => rhythm(readingLog().sessions, props.year));
  const most = createMemo(() => Math.max(1, ...r().hours.flat()));
  const byHour = createMemo(() => Array.from({ length: 24 }, (_, h) => r().hours.reduce((n, day) => n + day[h]!, 0)));
  const mostInAnHour = () => Math.max(1, ...byHour());
  const cells = 'grid flex-1 grid-cols-[repeat(24,minmax(0,1fr))]';
  return (
    <Show when={r().peak}>
      {(peak) => (
        <section class={card}>
          <h3 class={cardTitle}>
            Reading Rhythm
            <span class="font-normal">
              {' '}
              · mostly {hourName(peak().hour)} to {hourName(peak().hour + 3)}, and most on{' '}
              {weekdayName(peak().weekday, 'long')}s
            </span>
          </h3>
          <div class="flex items-end gap-2">
            <span class="w-9 flex-none" />
            <div class={`${cells} h-9 items-end`}>
              <For each={byHour()}>
                {(secs, h) => (
                  <div
                    class="mx-auto w-3/5 rounded-t-[2px] bg-accent/45"
                    style={{ height: secs ? `${Math.max(3, (secs / mostInAnHour()) * 100)}%` : '0' }}
                    title={`${hourName(h())} · ${duration(Math.round(secs))}`}
                  />
                )}
              </For>
            </div>
          </div>
          <For each={r().hours}>
            {(day, weekday) => (
              <div class="flex items-center gap-2">
                <span class="w-9 flex-none text-[11px] text-faint">{weekdayName(weekday(), 'short')}</span>
                <div class={`${cells} h-6 items-center`}>
                  <For each={day}>
                    {(secs, h) => (
                      <div
                        class="grid h-full place-items-center"
                        title={`${weekdayName(weekday(), 'long')} ${hourName(h())} · ${
                          secs >= 1 ? duration(Math.round(secs)) : 'nothing read'
                        }`}
                      >
                        <Show when={secs >= 1}>
                          {/* By area, as the eye reads a dot. */}
                          <span
                            class="rounded-full bg-accent"
                            style={{
                              width: `${4 + Math.sqrt(secs / most()) * 16}px`,
                              height: `${4 + Math.sqrt(secs / most()) * 16}px`,
                              opacity: 0.35 + Math.sqrt(secs / most()) * 0.65,
                            }}
                          />
                        </Show>
                      </div>
                    )}
                  </For>
                </div>
              </div>
            )}
          </For>
          <div class="mt-1 flex gap-2">
            <span class="w-9 flex-none" />
            <div class={`${cells} text-center text-[11px] text-faint`}>
              <For each={byHour()}>
                {(_, h) => <span class="whitespace-nowrap">{h() % 3 === 0 ? hourName(h()) : ''}</span>}
              </For>
            </div>
          </div>
        </section>
      )}
    </Show>
  );
}

/** Rows a ranked card shows. */
const TOP = 5;

/** A ranked card's row: a book (or a series, with no cover), what's said of it, and its figure. */
function Ranked(props: { book?: LoggedBook; title: JSX.Element; note: string; value: string; action?: JSX.Element }) {
  return (
    <li class="group flex items-center gap-2.5">
      <Show when={props.book}>{(b) => <Thumb book={b()} class="h-9 w-6" />}</Show>
      <div class="min-w-0 flex-1">
        <p class="truncate text-sm">{props.title}</p>
        <p class="truncate text-xs text-muted">{props.note}</p>
      </div>
      {props.action}
      <span class="flex-none text-right text-sm whitespace-nowrap text-muted tabular-nums">{props.value}</span>
    </li>
  );
}

/** The books finished in the year, the latest first: when, and all the time each was given. */
function Finished(props: { books: FinishedBook[]; year: number }) {
  const [all, setAll] = createSignal(false);
  return (
    <section class={card}>
      <h3 class={cardTitle}>
        Finished in {props.year}
        <span class="font-normal"> · {plural(props.books.length, 'book', 'books')}</span>
      </h3>
      <ul class="space-y-2.5">
        <For each={all() ? props.books : props.books.slice(0, TOP)}>
          {(b) => (
            <Ranked
              book={b.book}
              title={<Title bookId={b.book.bookId} title={b.book.title} />}
              note={[b.book.authors.join(', '), dayLabel(dayOf(b.at), { day: 'numeric', month: 'short' })]
                .filter(Boolean)
                .join(' · ')}
              value={duration(b.secs)}
              action={
                // Finished on your word, not its e-reader's: yours to take back.
                <Show when={b.book.saidFinished != null}>
                  <button
                    class={`${smallButton} flex-none opacity-0 group-hover:opacity-100 focus-visible:opacity-100`}
                    title="You marked it as finished: take that back, and it’s as its e-reader says"
                    onClick={() => void sayFinished(b.book, null)}
                  >
                    Not Finished
                  </button>
                </Show>
              }
            />
          )}
        </For>
      </ul>
      <Show when={props.books.length > TOP && !all()}>
        <div class="mt-3 flex justify-center">
          <button class={secondaryButton} onClick={() => setAll(true)}>
            Show All
          </button>
        </div>
      </Show>
    </section>
  );
}

/** The year's books by the time they were given. */
function MostRead(props: { books: YearBook[]; year: number }) {
  return (
    <section class={card}>
      <h3 class={cardTitle}>Most Read in {props.year}</h3>
      <ul class="space-y-2.5">
        <For each={props.books.slice(0, TOP)}>
          {(b) => (
            <Ranked
              book={b.book}
              title={<Title bookId={b.book.bookId} title={b.book.title} />}
              note={[b.book.authors.join(', '), `over ${plural(b.days, 'day', 'days')}`].filter(Boolean).join(' · ')}
              value={duration(b.secs)}
            />
          )}
        </For>
      </ul>
    </section>
  );
}

/** The books that couldn't be put down: the most of one book in two days running. */
function Binges(props: { days: Day[]; year: number }) {
  // Under an hour isn't one.
  const top = createMemo(() =>
    binges(props.days, props.year)
      .filter((b) => b.secs >= 3600)
      .slice(0, TOP),
  );
  const when = (b: Binge) => {
    const from = dayLabel(b.day, { day: 'numeric', month: 'short' });
    return b.twoDays ? `${from} and the day after` : `${from}, in a day`;
  };
  return (
    <Show when={top().length}>
      <section class={card}>
        <h3 class={cardTitle} title="The most of one book in two days running">
          Fastest Reading
        </h3>
        <ul class="space-y-2.5">
          <For each={top()}>
            {(b) => (
              <Ranked
                book={b.book}
                title={<Title bookId={b.book.bookId} title={b.book.title} />}
                note={when(b)}
                value={duration(b.secs)}
              />
            )}
          </For>
        </ul>
      </section>
    </Show>
  );
}

/** The year's series: how many of each one's books were read, and for how long. */
function SeriesRead(props: { books: YearBook[]; year: number }) {
  // Every book's series, whatever the library's list is narrowed to (`items` follows its search).
  const [seriesOf] = createResource(
    () => [library(), editRevision()] as const,
    async ([lib]) => {
      const rows = lib ? await api.listBooks('', 'title', 'asc', null).catch(() => []) : [];
      return new Map(rows.flatMap((b) => (b.series ? [[b.id, b.series] as const] : [])));
    },
  );
  const series = createMemo(() => {
    const all = new Map<string, { name: string; books: number; secs: number }>();
    for (const b of props.books) {
      const name = b.book.bookId == null ? undefined : seriesOf()?.get(b.book.bookId);
      if (!name) continue;
      const s = all.get(name) ?? { name, books: 0, secs: 0 };
      s.books += 1;
      s.secs += b.secs;
      all.set(name, s);
    }
    return [...all.values()].sort((a, b) => b.secs - a.secs).slice(0, TOP);
  });
  return (
    <Show when={series().length}>
      <section class={card}>
        <h3 class={cardTitle}>Series in {props.year}</h3>
        <ul class="space-y-2.5">
          <For each={series()}>
            {(s) => <Ranked title={s.name} note={plural(s.books, 'book', 'books')} value={duration(s.secs)} />}
          </For>
        </ul>
      </section>
    </Show>
  );
}

/** The year's days with reading, newest first: each day's books and time. */
function Days(props: { days: Day[] }) {
  const [shown, setShown] = createSignal(PAGE);
  return (
    <section class={`${card} min-w-0`}>
      <h3 class={cardTitle}>Days</h3>
      <Show when={props.days.length} fallback={<p class="text-sm text-muted">Nothing read this year.</p>}>
        <div>
          <For each={props.days.slice(0, shown())}>
            {(d, i) => (
              <>
                {/* A heading where the month changes. */}
                <Show when={props.days[i() - 1]?.day.slice(0, 7) !== d.day.slice(0, 7)}>
                  <h4 class="mt-5 mb-1.5 text-xs font-semibold first:mt-0">{dayLabel(d.day, { month: 'long' })}</h4>
                </Show>
                <div
                  class="flex gap-3 border-t border-line py-2.5"
                  title={`${dayLabel(d.day, { weekday: 'long', day: 'numeric', month: 'long' })} · ${duration(d.secs)}`}
                >
                  {/* The date, as on a calendar's page. */}
                  <div class="w-9 flex-none pt-0.5 text-center">
                    <div class="text-[11px]/3 text-faint">{dayLabel(d.day, { weekday: 'short' })}</div>
                    <div class="text-base/5 font-semibold tabular-nums">{Number(d.day.slice(8))}</div>
                  </div>
                  <ul class="min-w-0 flex-1 space-y-2">
                    <For each={d.entries}>
                      {(e) => (
                        <li class="flex items-center gap-2.5">
                          <Thumb book={e.book} class="h-9 w-6" />
                          <div class="min-w-0 flex-1">
                            <p class="truncate text-sm">
                              <Title bookId={e.book.bookId} title={e.book.title} />
                            </p>
                            <p class="truncate text-xs text-muted">
                              {[
                                e.book.authors.join(', '),
                                // Not every reader counts pages (Kobo's and Kobalt don't).
                                e.pages ? plural(e.pages, 'page', 'pages') : '',
                                e.book.bookId == null ? 'not in this library' : '',
                              ]
                                .filter(Boolean)
                                .join(' · ')}
                            </p>
                          </div>
                          <span class="w-14 flex-none text-right text-sm whitespace-nowrap text-muted tabular-nums">
                            {/* The words for it ("under a minute") don't fit the column. */}
                            {e.secs < 60 ? '<1m' : duration(e.secs)}
                          </span>
                        </li>
                      )}
                    </For>
                  </ul>
                </div>
              </>
            )}
          </For>
        </div>
        <Show when={props.days.length > shown()}>
          <div class="mt-4 flex justify-center">
            <button class={secondaryButton} onClick={() => setShown(shown() + PAGE * 2)}>
              Show Earlier
            </button>
          </div>
        </Show>
      </Show>
    </section>
  );
}

/**
 * The Reading page: what's being read, the chosen year at a glance (the
 * toolbar picks it), the last week, and each day's books and time. All of
 * it from the reading log (readingLog.ts).
 */
export function ReadingPage() {
  const run = createMemo(() => streaks(logDays()));
  const year = createMemo(() => yearTotals(logDays(), logYear()));
  const days = createMemo(() => logDays().filter((d) => d.day.startsWith(`${logYear()}-`)));
  const books = createMemo(() => yearBooks(logDays(), logYear()));
  const finished = createMemo(() => finishedIn(logReadings(), logYear()));
  /** Whose log this is, when it isn't yours. */
  const theirName = () =>
    logReader() === LOCAL_READER ? undefined : readers().find((r) => r.id === logReader())?.name;

  return (
    <Show
      when={logDays().length}
      fallback={
        <div class="m-auto max-w-md px-6 text-center text-sm text-muted">
          <Show
            when={theirName()}
            fallback={
              <>
                <p class="mb-2 text-fg">No reading recorded yet.</p>
                <p>
                  Plug in a Kobo, or an e-reader with KOReader or Kobalt on it, and what it recorded is read as it
                  connects. From a tablet or a backup, import KOReader’s{' '}
                  <span class="select-text">settings/statistics.sqlite3</span>, Kobalt’s{' '}
                  <span class="select-text">kobalt.sqlite</span> or Kobo’s{' '}
                  <span class="select-text">KoboReader.sqlite</span> with Import in the toolbar.
                </p>
              </>
            }
          >
            {(name) => (
              <>
                <p class="mb-2 text-fg">Nothing of {name()}’s recorded yet.</p>
                <p>
                  It comes when KOReader, signed in to the library server as {name()}, next syncs its reading
                  statistics. Or bring it from their device by hand: with this page showing {name()}, Import in the
                  toolbar takes KOReader’s <span class="select-text">settings/statistics.sqlite3</span>, Kobalt’s{' '}
                  <span class="select-text">kobalt.sqlite</span> or Kobo’s{' '}
                  <span class="select-text">KoboReader.sqlite</span>.
                </p>
              </>
            )}
          </Show>
        </div>
      }
    >
      <div class="relative min-h-0 flex-1 overflow-y-auto">
        <ScrollLine />
        <div class="mx-auto max-w-[1080px] space-y-4 p-6">
          {/* Now, side by side and as tall as each other: what's being read,
              and the numbers with the week under them (which takes up
              whatever height the books beside it need). */}
          <div class="grid grid-cols-[minmax(0,5fr)_minmax(0,4fr)] gap-4 max-[820px]:grid-cols-1">
            <CurrentlyReading />
            <div class="flex min-w-0 flex-col gap-3">
              <div class="grid grid-cols-2 gap-3">
                <Tile
                  value={plural(run().current, 'day', 'days')}
                  label={`In a row · best ${plural(run().best, 'day', 'days')}`}
                />
                <Tile value={year().secs ? duration(year().secs) : '0m'} label={`Read in ${logYear()}`} />
                <Tile value={year().days.toLocaleString()} label={`Days read in ${logYear()}`} />
                {/* How many were finished, once any reader has said so of a book. */}
                <Show
                  when={anyFinished(logReadings())}
                  fallback={<Tile value={year().books.toLocaleString()} label={`Books opened in ${logYear()}`} />}
                >
                  <Tile
                    value={finished().length.toLocaleString()}
                    label={`${finished().length === 1 ? 'Book' : 'Books'} finished in ${logYear()}`}
                    title={`${plural(year().books, 'book', 'books')} opened in ${logYear()}`}
                  />
                </Show>
              </div>
              <Week />
            </div>
          </div>

          <RecentHighlights />

          <section class={card}>
            <h3 class={cardTitle}>{logYear()}</h3>
            <YearGrid days={logDays()} year={logYear()} />
          </section>

          <ReadingRhythm year={logYear()} />

          {/* The year, book by book: day by day, and beside that what stands out of it. */}
          <div class="grid grid-cols-[minmax(0,5fr)_minmax(0,4fr)] items-start gap-4 max-[820px]:grid-cols-1">
            <Days days={days()} />
            <div class="flex min-w-0 flex-col gap-4">
              <Show when={finished().length}>
                <Finished books={finished()} year={logYear()} />
              </Show>
              <Show when={books().length}>
                <MostRead books={books()} year={logYear()} />
              </Show>
              <Binges days={logDays()} year={logYear()} />
              <SeriesRead books={books()} year={logYear()} />
            </div>
          </div>
        </div>
      </div>
    </Show>
  );
}
