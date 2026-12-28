// A question from a running Magnitide library action (`ui.ask`,
// `ui.ask-text`, `ui.select`): choices as buttons, a line of text, or a
// list to pick rows from. `askUser(...)` resolves to the choice's index, the
// text, the rows picked, or null when dismissed; <QuestionHost/> (mounted
// once in App) shows it.

import { createMemo, createSignal, onMount, Show, For } from 'solid-js';

import type { NativeSelectItem } from './bindings/NativeSelectItem';
import { primaryButton, secondaryButton } from './buttons';

type Answer = { choice: number } | { text: string } | { picked: number[] } | null;

type Request = {
  /** Who's asking. */
  title: string;
  question: string;
  choices: string[];
  /** Set for a text question. */
  placeholder: string | null;
  /** The text is a secret: typed into a masked field. */
  secret?: boolean;
  /** Set for a list to pick from. */
  items?: NativeSelectItem[] | null;
  /** Whether several rows of `items` may be picked. */
  multiple?: boolean;
  resolve(answer: Answer): void;
};

/** A list longer than this gets a filter box. */
const FILTER_FROM = 9;

const [request, setRequest] = createSignal<Request | null>(null);

export function askUser(options: Omit<Request, 'resolve'>): Promise<Answer> {
  request()?.resolve(null);
  return new Promise((resolve) => setRequest({ ...options, resolve }));
}

export function QuestionHost() {
  // Keyed: each question gets a dialog of its own, with nothing left of the one before.
  return (
    <Show when={request()} keyed>
      {(r) => <QuestionDialog request={r} />}
    </Show>
  );
}

function QuestionDialog(props: { request: Request }) {
  let dialog!: HTMLDialogElement;
  let first: HTMLElement | undefined;
  const [text, setText] = createSignal('');
  const items = () => props.request.items ?? null;
  const multiple = () => props.request.multiple ?? false;
  const [picked, setPicked] = createSignal<ReadonlySet<number>>(
    new Set(
      (props.request.items ?? [])
        .flatMap((item, i) => (item.selected && !item.disabled ? [i] : []))
        .slice(0, props.request.multiple ? undefined : 1),
    ),
  );
  const [filter, setFilter] = createSignal('');
  /** The rows the filter leaves, with their place in the whole list. */
  const shown = createMemo(() => {
    const words = filter().toLowerCase().split(/\s+/).filter(Boolean);
    return (items() ?? [])
      .map((item, index) => ({ item, index }))
      .filter(({ item }) => {
        const hay = `${item.title} ${item.subtitle} ${item.note}`.toLowerCase();
        return words.every((w) => hay.includes(w));
      });
  });
  const pickable = () => shown().filter(({ item }) => !item.disabled);
  const toggle = (index: number, on: boolean) =>
    setPicked((before) => {
      if (!multiple()) return new Set(on ? [index] : []);
      const next = new Set(before);
      if (on) next.add(index);
      else next.delete(index);
      return next;
    });
  /** Tick or clear the rows in view. */
  const setAll = (on: boolean) =>
    setPicked((before) => {
      const next = new Set(before);
      for (const { index } of pickable()) {
        if (on) next.add(index);
        else next.delete(index);
      }
      return next;
    });
  const done = (answer: Answer) => {
    props.request.resolve(answer);
    setRequest(null);
  };
  const submit = () => {
    if (items()) {
      if (picked().size) done({ picked: [...picked()].sort((a, b) => a - b) });
    } else if (props.request.placeholder !== null) done({ text: text() });
  };
  onMount(() => {
    dialog.showModal();
    first?.focus();
  });
  return (
    <dialog
      ref={dialog}
      aria-label={props.request.title}
      class="m-auto animate-menu-in rounded-dialog border border-line bg-popover p-0 text-fg shadow-lift"
      classList={{
        'w-[min(440px,calc(100vw-48px))]': !items(),
        'w-[min(620px,calc(100vw-48px))]': !!items(),
      }}
      onCancel={(e) => {
        e.preventDefault();
        done(null);
      }}
    >
      <form
        class="px-6 pt-5 pb-4"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <h2 class="mb-2 text-base font-semibold">{props.request.title}</h2>
        <p class="text-sm whitespace-pre-line text-muted select-text">{props.request.question}</p>
        <Show when={!items() && props.request.placeholder !== null}>
          <input
            ref={(el) => (first = el)}
            type={props.request.secret ? 'password' : 'text'}
            autocomplete="off"
            spellcheck={false}
            class="mt-3 h-8 w-full rounded-control border border-line bg-field px-2.5 text-sm outline-none focus:border-focus focus:ring-3 focus:ring-focus/20"
            aria-label={props.request.question}
            placeholder={props.request.placeholder ?? ''}
            value={text()}
            onInput={(e) => setText(e.currentTarget.value)}
          />
        </Show>
        <Show when={items()}>
          {(all) => (
            <>
              <Show when={all().length >= FILTER_FROM}>
                <input
                  ref={(el) => (first = el)}
                  type="search"
                  class="mt-3 h-8 w-full rounded-control border border-line bg-field px-2.5 text-sm outline-none focus:border-focus focus:ring-3 focus:ring-focus/20"
                  aria-label="Filter the list"
                  placeholder="Filter"
                  value={filter()}
                  onInput={(e) => setFilter(e.currentTarget.value)}
                />
              </Show>
              <div class="mt-3 flex items-baseline gap-3 text-xs text-muted">
                <span class="tabular-nums">
                  {multiple() ? `${picked().size} of ${all().length} selected` : `${all().length} to choose from`}
                  <Show when={shown().length !== all().length}> · {shown().length} shown</Show>
                </span>
                <Show when={multiple()}>
                  <span class="ml-auto flex gap-3">
                    <button
                      type="button"
                      class="text-accent hover:underline disabled:text-faint disabled:no-underline"
                      disabled={pickable().every(({ index }) => picked().has(index))}
                      onClick={() => setAll(true)}
                    >
                      Select All
                    </button>
                    <button
                      type="button"
                      class="text-accent hover:underline disabled:text-faint disabled:no-underline"
                      disabled={!pickable().some(({ index }) => picked().has(index))}
                      onClick={() => setAll(false)}
                    >
                      Select None
                    </button>
                  </span>
                </Show>
              </div>
              <ul
                class="mt-1.5 max-h-[min(52vh,420px)] overflow-y-auto rounded-control border border-line bg-field"
                role={multiple() ? 'group' : 'radiogroup'}
                aria-label={props.request.question}
              >
                <For
                  each={shown()}
                  fallback={<li class="px-3 py-6 text-center text-sm text-muted">Nothing matches.</li>}
                >
                  {({ item, index }, i) => (
                    <li class="border-b border-line/60 [contain-intrinsic-size:auto_44px] [content-visibility:auto] last:border-b-0">
                      <label
                        class="flex items-center gap-3 px-3 py-2 text-sm"
                        classList={{
                          'cursor-pointer hover:bg-hover': !item.disabled,
                          'text-muted': !!item.disabled,
                        }}
                        title={item.disabled ?? undefined}
                      >
                        <input
                          ref={(el) => {
                            if (i() === 0 && !first) first = el;
                          }}
                          type={multiple() ? 'checkbox' : 'radio'}
                          name="plugin-question-row"
                          class="shrink-0 accent-accent"
                          disabled={!!item.disabled}
                          checked={picked().has(index)}
                          onChange={(e) => toggle(index, e.currentTarget.checked)}
                        />
                        <span class="min-w-0 flex-1">
                          <span class="block truncate" classList={{ 'font-medium': !item.disabled }}>
                            {item.title}
                          </span>
                          <Show when={item.subtitle}>
                            <span class="block truncate text-xs text-muted">{item.subtitle}</span>
                          </Show>
                        </span>
                        <Show when={item.disabled ?? item.note}>
                          {(note) => (
                            <span
                              class="max-w-[45%] shrink-0 truncate text-xs text-muted"
                              classList={{ italic: !!item.disabled }}
                            >
                              {note()}
                            </span>
                          )}
                        </Show>
                      </label>
                    </li>
                  )}
                </For>
              </ul>
            </>
          )}
        </Show>
      </form>
      <div class="flex flex-wrap justify-end gap-2 border-t border-line px-6 py-3">
        <button type="button" class={secondaryButton} onClick={() => done(null)}>
          Cancel
        </button>
        <Show
          when={!items() && props.request.placeholder === null}
          fallback={
            <button type="button" class={primaryButton} disabled={!!items() && !picked().size} onClick={submit}>
              {items() && multiple() && picked().size ? `Choose ${picked().size}` : items() ? 'Choose' : 'OK'}
            </button>
          }
        >
          <For each={props.request.choices}>
            {(choice, i) => (
              <button
                type="button"
                ref={(el) => {
                  if (i() === 0) first = el;
                }}
                class={i() === 0 ? primaryButton : secondaryButton}
                onClick={() => done({ choice: i() })}
              >
                {choice}
              </button>
            )}
          </For>
        </Show>
      </div>
    </dialog>
  );
}
