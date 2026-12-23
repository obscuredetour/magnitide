import { createMemo, createSignal, For, type JSX, Show } from 'solid-js';

import { secondaryButton } from '../buttons';
import { items, setDetailsOpen, setSelectedId } from '../library';
import { percent, progressOf, readingOf } from '../reading';
import {
  currentlyReading,
  type Day,
  dayOf,
  duration,
  lastWeek,
  logDays,
  logReadings,
  logYear,
  streaks,
  today,
  yearTotals,
} from '../readingLog';
import { setPage } from '../view';
import { plural } from '../writeback';
import { Cover } from './Cover';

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

/** "today", "yesterday", or the date. */
function when(secs: number): string {
  const day = dayOf(secs);
  if (day === today()) return 'today';
  if (day === dayOf(Date.now() / 1000 - 86_400)) return 'yesterday';
  return dayLabel(day, { day: 'numeric', month: 'short' });
}

/** The books being read: how far, for how long, and about how long is left. */
function CurrentlyReading() {
  const books = createMemo(() => currentlyReading(logReadings(), (id) => progressOf(readingOf().get(id))));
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
                <li class="flex gap-3">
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
                    <p class="truncate text-sm font-semibold">
                      <Title bookId={r.book.bookId} title={r.book.title} />
                    </p>
                    <p class="truncate text-xs text-muted">{r.book.authors.join(', ')}</p>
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

function Tile(props: { value: JSX.Element; label: JSX.Element }) {
  return (
    <div class="rounded-card bg-element px-4 py-3">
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
    <section class={card}>
      <h3 class={cardTitle}>
        Last 7 Days
        <span class="font-normal"> · {total() ? duration(total()) : 'nothing read'}</span>
      </h3>
      <div class="flex h-28 items-end gap-2">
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

/** The year's days with reading, newest first: each day's books and time. */
function Days(props: { days: Day[] }) {
  const [shown, setShown] = createSignal(PAGE);
  return (
    <section class={`${card} min-w-0`}>
      <h3 class={cardTitle}>Days</h3>
      <Show when={props.days.length} fallback={<p class="text-sm text-muted">Nothing read this year.</p>}>
        <div class="space-y-4">
          <For each={props.days.slice(0, shown())}>
            {(d) => (
              <div>
                <h4 class="mb-1 flex items-baseline gap-2 border-b border-line pb-1 text-xs font-semibold">
                  <span class="flex-1">{dayLabel(d.day, { weekday: 'long', day: 'numeric', month: 'long' })}</span>
                  <span class="font-normal text-muted tabular-nums">{duration(d.secs)}</span>
                </h4>
                <ul>
                  <For each={d.entries}>
                    {(e) => (
                      <li class="flex items-baseline gap-3 py-1 text-sm">
                        <span class="min-w-0 flex-1 truncate">
                          <Title bookId={e.book.bookId} title={e.book.title} />
                          <Show when={e.book.authors.length}>
                            <span class="text-muted"> · {e.book.authors.join(', ')}</span>
                          </Show>
                          <Show when={e.book.bookId == null}>
                            <span class="text-faint" title="No book in the open library matches it">
                              {' '}
                              · not in this library
                            </span>
                          </Show>
                        </span>
                        {/* Not every reader counts pages (Kobo's and Kobalt don't). */}
                        <Show when={e.pages}>
                          <span class="flex-none text-xs text-faint tabular-nums">
                            {plural(e.pages, 'page', 'pages')}
                          </span>
                        </Show>
                        <span class="w-16 flex-none text-right text-muted tabular-nums">{duration(e.secs)}</span>
                      </li>
                    )}
                  </For>
                </ul>
              </div>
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

  return (
    <Show
      when={logDays().length}
      fallback={
        <div class="m-auto max-w-md px-6 text-center text-sm text-muted">
          <p class="mb-2 text-fg">No reading recorded yet.</p>
          <p>
            Plug in a Kobo, or an e-reader with KOReader or Kobalt on it, and what it recorded is read as it connects.
            From a tablet or a backup, import KOReader’s <span class="select-text">settings/statistics.sqlite3</span>,
            Kobalt’s <span class="select-text">kobalt.sqlite</span> or Kobo’s{' '}
            <span class="select-text">KoboReader.sqlite</span> with Import in the toolbar.
          </p>
        </div>
      }
    >
      <div class="min-h-0 flex-1 overflow-y-auto">
        <div class="mx-auto max-w-[1080px] space-y-4 p-6">
          <div class="grid grid-cols-[minmax(0,5fr)_minmax(0,4fr)] items-start gap-4 max-[820px]:grid-cols-1">
            <CurrentlyReading />
            <div class="grid grid-cols-2 gap-3">
              <Tile
                value={plural(run().current, 'day', 'days')}
                label={`In a row · best ${plural(run().best, 'day', 'days')}`}
              />
              <Tile value={year().secs ? duration(year().secs) : '0m'} label={`Read in ${logYear()}`} />
              <Tile value={year().days.toLocaleString()} label={`Days read in ${logYear()}`} />
              <Tile value={year().books.toLocaleString()} label={`Books opened in ${logYear()}`} />
            </div>
          </div>

          <section class={card}>
            <h3 class={cardTitle}>{logYear()}</h3>
            <YearGrid days={logDays()} year={logYear()} />
          </section>

          <div class="grid grid-cols-[minmax(0,4fr)_minmax(0,5fr)] items-start gap-4 max-[820px]:grid-cols-1">
            <Week />
            <Days days={days()} />
          </div>
        </div>
      </div>
    </Show>
  );
}
