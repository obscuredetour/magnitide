import { createEffect, createMemo, createSignal, For, on, onCleanup, onMount, Show } from 'solid-js';
import { Portal } from 'solid-js/web';

import { secondaryButton, smallButton } from '../buttons';
import { type Highlight, highlightsMarkdown, highlightsOf, passageText } from '../readingLog';
import { toast } from '../toast';
import { plural } from '../writeback';

/** How many the details show; the rest are in the dialog. */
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
 * Words that may run long: the first four lines, and More for the rest
 * where there is any (by how they're laid out, so it follows the width).
 */
function Clamped(props: { class: string; children: string; label?: string }) {
  let words!: HTMLParagraphElement;
  const [open, setOpen] = createSignal(false);
  const [long, setLong] = createSignal(false);
  onMount(() => {
    // Opened, they stay opened whatever the width does.
    const measure = () => !open() && setLong(words.scrollHeight > words.clientHeight + 1);
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(words);
    onCleanup(() => watch.disconnect());
  });
  return (
    <>
      <p ref={words} class={props.class} classList={{ 'line-clamp-4': !open() }}>
        <Show when={props.label}>
          <span class="font-semibold">{props.label}</span>{' '}
        </Show>
        {props.children}
      </p>
      <Show when={long()}>
        <button class="cursor-pointer text-xs text-link hover:underline" onClick={() => setOpen(!open())}>
          {open() ? 'Less' : 'More'}
        </button>
      </Show>
    </>
  );
}

const passage = 'font-serif text-sm/[1.6] whitespace-pre-line select-text';
const note = 'mt-1 text-xs/[1.5] whitespace-pre-line select-text';

/**
 * The passages you marked in a book and what you wrote about them, in its
 * details: the first few in the order they come in the book, a long one cut
 * short until asked for, and all of them in a dialog of their own. From the
 * reading log (readingLog.ts), which has them from your e-readers; nothing
 * shows for a book with none.
 */
export function BookHighlights(props: {
  id: number;
  title: string;
  authors: string[];
  class: string;
  labelClass: string;
}) {
  const all = createMemo(() => highlightsOf(props.id));
  const [showAll, setShowAll] = createSignal(false);
  // The dialog is one book's: it doesn't follow to another.
  createEffect(
    on(
      () => props.id,
      () => setShowAll(false),
      { defer: true },
    ),
  );
  const markdown = () => highlightsMarkdown(props.title, props.authors, all());
  const copy = () =>
    navigator.clipboard.writeText(markdown()).then(
      () => toast(`Copied ${plural(all().length, 'highlight', 'highlights')} as Markdown`),
      () => toast("Couldn't copy the highlights", { error: true }),
    );

  return (
    <Show when={all().length}>
      <section class={props.class}>
        <div class="flex items-center justify-between gap-2">
          <h3 class={props.labelClass}>
            <button
              class="cursor-pointer tracking-[inherit] uppercase hover:text-fg"
              title="Read them all, whole, in a window of their own"
              onClick={() => setShowAll(true)}
            >
              Highlights <span class="font-normal tabular-nums">· {all().length.toLocaleString()}</span>
            </button>
          </h3>
          <button class={smallButton} title="Copy them all as Markdown, to paste into your notes" onClick={copy}>
            Copy All
          </button>
        </div>
        <ul class="space-y-3">
          <For each={all().slice(0, FIRST)}>
            {(h) => (
              <li class="border-l-2 border-accent/60 pl-3">
                <Show when={h.text}>
                  <Clamped class={passage}>{passageText(h.text)}</Clamped>
                </Show>
                <Show when={h.note}>
                  {(words) => (
                    <Clamped class={note} label="Note">
                      {words()}
                    </Clamped>
                  )}
                </Show>
                <Show when={h.chapter || h.made != null}>
                  <p class="mt-1 text-[11px] text-muted">{[h.chapter, made(h)].filter(Boolean).join(' · ')}</p>
                </Show>
              </li>
            )}
          </For>
        </ul>
        <Show when={all().length > FIRST}>
          <button class={smallButton} onClick={() => setShowAll(true)}>
            Show All
          </button>
        </Show>
        <Show when={showAll()}>
          <HighlightsDialog
            title={props.title}
            highlights={all()}
            markdown={markdown}
            onClose={() => setShowAll(false)}
          />
        </Show>
      </section>
    </Show>
  );
}

/** A chapter's highlights, or those between chapters that have no name. */
type Chapter = { name: string | null; highlights: Highlight[] };

/** A book's highlights under their chapters, in the order they come. */
function chapters(highlights: Highlight[]): Chapter[] {
  const out: Chapter[] = [];
  for (const h of highlights) {
    const last = out.at(-1);
    if (last && last.name === h.chapter) last.highlights.push(h);
    else out.push({ name: h.chapter, highlights: [h] });
  }
  return out;
}

/**
 * Every highlight in a book, to read through: whole, under their chapters'
 * names, in the order they come in the book.
 */
function HighlightsDialog(props: { title: string; highlights: Highlight[]; markdown(): string; onClose(): void }) {
  let dialog!: HTMLDialogElement;
  // Said on the button: a toast would be behind the dialog.
  const [copied, setCopied] = createSignal<'yes' | 'no' | null>(null);
  let settle: number | undefined;
  const copy = () =>
    navigator.clipboard
      .writeText(props.markdown())
      .then(
        () => setCopied('yes'),
        () => setCopied('no'),
      )
      .then(() => {
        clearTimeout(settle);
        settle = window.setTimeout(() => setCopied(null), 2500);
      });
  onMount(() => dialog.showModal());
  onCleanup(() => clearTimeout(settle));

  return (
    <Portal>
      <dialog
        ref={dialog}
        aria-label={`Highlights in ${props.title}`}
        class="m-auto h-[min(760px,calc(100vh-48px))] w-[min(720px,calc(100vw-48px))] animate-menu-in overflow-hidden rounded-dialog border border-line bg-popover p-0 text-fg shadow-lift"
        onCancel={(e) => {
          e.preventDefault();
          props.onClose();
        }}
      >
        <div class="flex h-full flex-col">
          <header class="flex items-center gap-3 border-b border-line px-5 py-3">
            <div class="min-w-0 flex-1">
              <h2 class="flex items-center gap-2 font-serif text-lg font-semibold">
                Highlights
                <span class="rounded-chip bg-element px-2 py-0.5 font-sans text-xs font-medium text-muted tabular-nums">
                  {props.highlights.length.toLocaleString()}
                </span>
              </h2>
              <p class="truncate text-xs text-muted">{props.title}</p>
            </div>
            <button class={secondaryButton} title="Copy them all as Markdown, to paste into your notes" onClick={copy}>
              {copied() === 'yes' ? 'Copied' : copied() === 'no' ? 'Couldn’t Copy' : 'Copy All'}
            </button>
            <button class={secondaryButton} onClick={() => props.onClose()}>
              Close
            </button>
          </header>
          <div class="min-h-0 flex-1 space-y-6 overflow-y-auto px-6 py-5">
            <For each={chapters(props.highlights)}>
              {(chapter) => (
                <section class="space-y-4">
                  <Show when={chapter.name}>
                    <h3 class="text-[11px] font-semibold tracking-[.06em] text-muted uppercase">{chapter.name}</h3>
                  </Show>
                  <ul class="space-y-4">
                    <For each={chapter.highlights}>
                      {(h) => (
                        <li class="border-l-2 border-accent/60 pl-4">
                          <Show when={h.text}>
                            <p class="font-serif text-[15px]/[1.65] whitespace-pre-line select-text">
                              {passageText(h.text)}
                            </p>
                          </Show>
                          <Show when={h.note}>
                            <p class="mt-1.5 text-sm/[1.5] whitespace-pre-line select-text">
                              <span class="font-semibold">Note</span> {h.note}
                            </p>
                          </Show>
                          <Show when={h.made != null}>
                            <p class="mt-1 text-[11px] text-muted">{made(h)}</p>
                          </Show>
                        </li>
                      )}
                    </For>
                  </ul>
                </section>
              )}
            </For>
          </div>
        </div>
      </dialog>
    </Portal>
  );
}
