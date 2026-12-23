import { createMemo, createSignal, For, onMount, Show } from 'solid-js';
import X from 'lucide-solid/icons/x';

import { backdropDismiss } from '../backdrop';
import { secondaryButton } from '../buttons';
import { setDetailsOpen, setSelectedId } from '../library';
import { type Day, dayOf, duration, importStatisticsFile, logDays, setLogOpen } from '../readingLog';
import { plural } from '../writeback';
import { Icon } from './Icon';

/** Weeks across the year's grid. */
const WEEKS = 53;
/** Days listed before "Show Earlier". */
const PAGE = 60;

const dayLabel = (day: string, opts: Intl.DateTimeFormatOptions) =>
  new Date(`${day}T12:00:00`).toLocaleDateString(undefined, opts);

/** How strongly a day shows in the grid: 0 (nothing read) to 4. */
function level(secs: number): number {
  if (secs <= 0) return 0;
  const minutes = secs / 60;
  return minutes < 15 ? 1 : minutes < 45 ? 2 : minutes < 90 ? 3 : 4;
}

const SHADES = ['bg-element', 'bg-accent/30', 'bg-accent/50', 'bg-accent/75', 'bg-accent'];

/** The last year, a square a day (weeks across, Monday at the top), darker the more was read. */
function YearGrid(props: { days: Day[] }) {
  const weeks = createMemo(() => {
    const read = new Map(props.days.map((d) => [d.day, d.secs]));
    const today = new Date();
    today.setHours(12, 0, 0, 0);
    // The Monday of the week that starts the grid.
    const start = new Date(today);
    start.setDate(today.getDate() - ((today.getDay() + 6) % 7) - (WEEKS - 1) * 7);
    const out: { day: string; secs: number }[][] = [];
    for (let w = 0; w < WEEKS; w++) {
      const week = [];
      for (let d = 0; d < 7; d++) {
        const date = new Date(start);
        date.setDate(start.getDate() + w * 7 + d);
        if (date > today) break;
        const day = dayOf(date.getTime() / 1000);
        week.push({ day, secs: read.get(day) ?? 0 });
      }
      out.push(week);
    }
    return out;
  });
  /** The month's name over the first week that starts in it. */
  const month = (w: number) => {
    const first = weeks()[w]?.[0]?.day;
    const before = weeks()[w - 1]?.[0]?.day;
    return first && (!before || before.slice(0, 7) !== first.slice(0, 7)) ? dayLabel(first, { month: 'short' }) : '';
  };

  return (
    <div class="overflow-x-auto pb-1" role="img" aria-label="Reading over the last year, a square for each day">
      <div class="inline-grid grid-flow-col grid-rows-[auto_repeat(7,11px)] gap-[2px]">
        <For each={weeks()}>
          {(week, w) => (
            <>
              <div class="h-4 w-[11px] overflow-visible text-[10px] whitespace-nowrap text-faint">{month(w())}</div>
              <For each={[0, 1, 2, 3, 4, 5, 6]}>
                {(d) => (
                  <Show when={week[d]} fallback={<div class="size-[11px]" />}>
                    {(cell) => (
                      <div
                        class={`size-[11px] rounded-[2px] ${SHADES[level(cell().secs)]}`}
                        title={`${dayLabel(cell().day, { weekday: 'short', day: 'numeric', month: 'long', year: 'numeric' })} · ${
                          cell().secs ? duration(cell().secs) : 'nothing read'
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
    </div>
  );
}

/** The reading log: a year at a glance, then each day's books and time, newest first. */
export function ReadingLog() {
  let dialog!: HTMLDialogElement;
  onMount(() => dialog.showModal());
  const close = () => setLogOpen(false);
  const [shown, setShown] = createSignal(PAGE);

  /** The last 365 days, summed. */
  const year = createMemo(() => {
    const since = dayOf(Date.now() / 1000 - 365 * 86_400);
    const days = logDays().filter((d) => d.day > since);
    const books = new Set(days.flatMap((d) => d.entries.map((e) => e.book.id)));
    return { secs: days.reduce((n, d) => n + d.secs, 0), days: days.length, books: books.size };
  });

  const show = (bookId: number) => {
    setSelectedId(bookId);
    setDetailsOpen(true);
    close();
  };

  return (
    <dialog
      ref={dialog}
      aria-label="Reading log"
      class="m-auto flex h-[min(760px,calc(100vh-48px))] w-[min(780px,calc(100vw-48px))] animate-menu-in flex-col overflow-hidden rounded-dialog border border-line bg-popover p-0 text-fg shadow-lift"
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
      {...backdropDismiss(() => dialog, { close })}
    >
      <header class="flex flex-none items-center gap-3 border-b border-line px-6 py-4">
        <h2 class="flex-1 font-serif text-xl font-semibold">Reading Log</h2>
        <button class={secondaryButton} onClick={() => void importStatisticsFile()}>
          Import from a File…
        </button>
        <button
          class="grid size-8 cursor-pointer place-items-center rounded-control text-muted hover:bg-hover hover:text-fg"
          title="Close (Esc)"
          aria-label="Close"
          onClick={close}
        >
          <Icon of={X} />
        </button>
      </header>

      <Show
        when={logDays().length}
        fallback={
          <div class="m-auto max-w-md px-6 text-center text-sm text-muted">
            <p class="mb-2 text-fg">No reading recorded yet.</p>
            <p>
              Plug in a Kobo, or an e-reader with KOReader or Kobalt on it, and what it recorded is read as it connects.
              From a tablet or a backup, import KOReader’s <span class="select-text">settings/statistics.sqlite3</span>,
              Kobalt’s <span class="select-text">kobalt.sqlite</span> or Kobo’s{' '}
              <span class="select-text">KoboReader.sqlite</span> with the button above.
            </p>
          </div>
        }
      >
        <div class="min-h-0 flex-1 overflow-y-auto px-6 py-5">
          <p class="mb-3 text-sm text-muted">
            <strong class="font-semibold text-fg">{duration(year().secs)}</strong> read on{' '}
            {plural(year().days, 'day', 'days')} in the last year, across {plural(year().books, 'book', 'books')}.
          </p>
          <YearGrid days={logDays()} />

          <div class="mt-6 space-y-5">
            <For each={logDays().slice(0, shown())}>
              {(d) => (
                <section>
                  <h3 class="mb-1 flex items-baseline gap-2 border-b border-line pb-1 text-xs font-semibold">
                    <span class="flex-1">
                      {dayLabel(d.day, { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' })}
                    </span>
                    <span class="font-normal text-muted tabular-nums">{duration(d.secs)}</span>
                  </h3>
                  <ul>
                    <For each={d.entries}>
                      {(e) => (
                        <li class="flex items-baseline gap-3 py-1 text-sm">
                          <span class="min-w-0 flex-1 truncate">
                            <Show when={e.book.bookId} fallback={<span>{e.book.title || 'Untitled'}</span>}>
                              {(id) => (
                                <button
                                  class="cursor-pointer text-left hover:text-link hover:underline"
                                  title="Show in the library"
                                  onClick={() => show(id())}
                                >
                                  {e.book.title || 'Untitled'}
                                </button>
                              )}
                            </Show>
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
                          {/* Not every reader counts pages (Kobalt doesn't). */}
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
                </section>
              )}
            </For>
          </div>
          <Show when={logDays().length > shown()}>
            <div class="mt-5 flex justify-center">
              <button class={secondaryButton} onClick={() => setShown(shown() + PAGE * 2)}>
                Show Earlier
              </button>
            </div>
          </Show>
        </div>
      </Show>
    </dialog>
  );
}
