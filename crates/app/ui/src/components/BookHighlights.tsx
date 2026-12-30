import { createEffect, createMemo, createSignal, For, on, Show } from 'solid-js';

import { smallButton } from '../buttons';
import { type Highlight, highlightsMarkdown, highlightsOf } from '../readingLog';
import { toast } from '../toast';
import { plural } from '../writeback';

/** How many show before Show All. */
const FIRST = 3;

/** The day one was made, with its year when that isn't this one. */
const made = (h: Highlight) =>
  h.made == null
    ? ''
    : new Date(h.made * 1000).toLocaleDateString(undefined, {
        day: 'numeric',
        month: 'short',
        year: new Date(h.made * 1000).getFullYear() === new Date().getFullYear() ? undefined : 'numeric',
      });

/**
 * The passages you marked in a book and what you wrote about them, in its
 * details: in the order they come in the book, the first few until asked
 * for the rest, and all of them to copy as Markdown. From the reading log
 * (readingLog.ts), which has them from your e-readers; nothing shows for a
 * book with none.
 */
export function BookHighlights(props: {
  id: number;
  title: string;
  authors: string[];
  class: string;
  labelClass: string;
}) {
  const all = createMemo(() => highlightsOf(props.id));
  const [open, setOpen] = createSignal(false);
  // Another book starts with its first few.
  createEffect(
    on(
      () => props.id,
      () => setOpen(false),
      { defer: true },
    ),
  );
  const shown = () => (open() ? all() : all().slice(0, FIRST));
  const copy = () =>
    navigator.clipboard.writeText(highlightsMarkdown(props.title, props.authors, all())).then(
      () => toast(`Copied ${plural(all().length, 'highlight', 'highlights')} as Markdown`),
      () => toast("Couldn't copy the highlights", { error: true }),
    );

  return (
    <Show when={all().length}>
      <section class={props.class}>
        <div class="flex items-center justify-between gap-2">
          <h3 class={props.labelClass}>
            Highlights <span class="font-normal tabular-nums">· {all().length.toLocaleString()}</span>
          </h3>
          <button class={smallButton} title="Copy them all as Markdown, to paste into your notes" onClick={copy}>
            Copy All
          </button>
        </div>
        <ul class="space-y-3">
          <For each={shown()}>
            {(h) => (
              <li class="border-l-2 border-accent/60 pl-3">
                <Show when={h.text}>
                  <p class="font-serif text-sm/[1.6] whitespace-pre-line select-text">{h.text}</p>
                </Show>
                <Show when={h.note}>
                  <p class="mt-1 text-xs/[1.5] whitespace-pre-line select-text">
                    <span class="font-semibold">Note</span> {h.note}
                  </p>
                </Show>
                <Show when={h.chapter || h.made != null}>
                  <p class="mt-1 text-[11px] text-muted">{[h.chapter, made(h)].filter(Boolean).join(' · ')}</p>
                </Show>
              </li>
            )}
          </For>
        </ul>
        <Show when={all().length > FIRST}>
          <button class={smallButton} onClick={() => setOpen(!open())}>
            {open() ? 'Show Fewer' : 'Show All'}
          </button>
        </Show>
      </section>
    </Show>
  );
}
