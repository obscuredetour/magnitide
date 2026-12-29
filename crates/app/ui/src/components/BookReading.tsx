import { createMemo, For, Show } from 'solid-js';

import { smallButton } from '../buttons';
import { progressOf, readingOf } from '../reading';
import {
  addDays,
  type BookReading as Reading,
  bookReading,
  dayOf,
  duration,
  ownDays,
  ownReadings,
  sayFinished,
  today,
} from '../readingLog';
import { readingPageShown, setPage } from '../view';

/** The most days the bars show one by one; a longer stretch shows only the days with reading. */
const SPAN = 60;

const dayLabel = (day: string, opts: Intl.DateTimeFormatOptions) =>
  new Date(`${day}T12:00:00`).toLocaleDateString(undefined, opts);

/** A date, with its year when that isn't this one. */
const date = (day: string) =>
  dayLabel(day, {
    day: 'numeric',
    month: 'short',
    year: day.startsWith(`${new Date().getFullYear()}-`) ? undefined : 'numeric',
  });

function Figure(props: { value: string; label: string }) {
  return (
    <div class="min-w-0">
      <p class="truncate text-sm font-semibold tabular-nums">{props.value}</p>
      <p class="truncate text-[11px] text-muted">{props.label}</p>
    </div>
  );
}

/**
 * A book's own reading, in its details: its time, the days it was read on
 * and its longest, a bar a day from the first to the last, when those were,
 * and about how long is left. From the reading log (readingLog.ts); nothing
 * shows for a book the log doesn't know.
 */
export function BookReading(props: { id: number; labelClass: string }) {
  const reading = createMemo(() =>
    bookReading(ownDays(), ownReadings(), props.id, progressOf(readingOf().get(props.id)) ?? null),
  );
  /** A bar a day: every day of the stretch while that's short enough to see, else the days with reading. */
  const bars = ({ days, first, last }: Reading) => {
    const all: { day: string; secs: number }[] = [];
    const on = new Map(days.map((d) => [d.day, d.secs]));
    for (let day = first, n = 0; day <= last; day = addDays(day, 1), n++) {
      if (n >= SPAN) return days;
      all.push({ day, secs: on.get(day) ?? 0 });
    }
    return all;
  };

  return (
    <Show when={reading()}>
      {(r) => (
        <section class="space-y-2.5">
          <h3 class={props.labelClass}>
            <Show when={readingPageShown()} fallback="Reading">
              <button
                class="cursor-pointer tracking-[inherit] uppercase hover:text-fg"
                title="Show the Reading page"
                onClick={() => setPage('reading')}
              >
                Reading
              </button>
            </Show>
          </h3>
          <div class="grid grid-cols-4 gap-3">
            <Figure value={duration(r().secs)} label="read" />
            <Figure value={r().days.length.toLocaleString()} label={r().days.length === 1 ? 'day' : 'days'} />
            <Figure value={duration(Math.round(r().secs / r().days.length))} label="a day" />
            <Figure value={duration(r().longest)} label="longest day" />
          </div>
          <Show when={r().days.length > 1}>
            <div class="flex h-10 items-end gap-px" aria-hidden="true">
              <For each={bars(r())}>
                {(d) => (
                  <div
                    class="min-w-0 flex-1 rounded-t-[1px]"
                    classList={{ 'bg-accent/70': d.secs > 0, 'bg-line': !d.secs }}
                    style={{ height: d.secs ? `${Math.max(8, (d.secs / r().longest) * 100)}%` : '1px' }}
                    title={`${dayLabel(d.day, { weekday: 'short', day: 'numeric', month: 'short' })} · ${
                      d.secs ? duration(d.secs) : 'nothing read'
                    }`}
                  />
                )}
              </For>
            </div>
          </Show>
          <p class="text-xs text-muted">
            {[
              r().days.length > 1 ? `${date(r().first)} to ${date(r().last)}` : date(r().first),
              // A book being read again was still finished when it was (a finished one says so below).
              r().finished != null && r().status !== 'finished' ? `finished ${date(dayOf(r().finished!))}` : '',
              r().status === 'on-hold' ? 'on hold' : '',
              r().left != null ? `about ${duration(r().left!)} left` : '',
            ]
              .filter(Boolean)
              .join(' · ')}
          </p>
          {/* Finished, and when: as its e-reader says, or as you do. An e-reader
              often never hears of it (a book left at 99%, before the pages after
              its end), so it can be said here, the day put right, and taken back. */}
          <Show when={r().logged}>
            {(logged) => (
              <Show
                when={r().status === 'finished' && r().finished != null}
                fallback={
                  <button
                    class={smallButton}
                    title={`Finished ${date(r().last)}, the last day it was read: the day can be changed afterwards`}
                    onClick={() => void sayFinished(logged(), r().last)}
                  >
                    Mark as Finished
                  </button>
                }
              >
                <div class="flex flex-wrap items-center gap-2 text-xs text-muted">
                  <label class="flex items-center gap-2">
                    Finished
                    <input
                      class="h-7 rounded-control border border-line bg-field px-2 text-fg outline-none focus:border-focus focus:ring-3 focus:ring-focus/20"
                      type="date"
                      value={dayOf(r().finished!)}
                      max={today()}
                      onChange={(e) => e.currentTarget.value && void sayFinished(logged(), e.currentTarget.value)}
                    />
                  </label>
                  <Show when={logged().saidFinished != null}>
                    <button
                      class={smallButton}
                      title="You marked it as finished: take that back, and it’s as its e-reader says"
                      onClick={() => void sayFinished(logged(), null)}
                    >
                      Not Finished
                    </button>
                  </Show>
                </div>
              </Show>
            )}
          </Show>
        </section>
      )}
    </Show>
  );
}
