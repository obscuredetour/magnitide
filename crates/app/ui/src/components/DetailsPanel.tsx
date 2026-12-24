import { createEffect, createResource, createSignal, For, Match, onCleanup, Show, Switch } from 'solid-js';
import SquareLibrary from 'lucide-solid/icons/square-library';
import X from 'lucide-solid/icons/x';
import Pencil from 'lucide-solid/icons/pencil';

import { api, type BookDetails, type CustomDetail, errorMessage, fileManagerName, type MatchedBy } from '../api';
import { openEditor } from '../editor';
import { DETAILS_WIDTH, detailsWidth, readingPageShown, setDetailsWidth, setPage } from '../view';
import { editRevision, library, openBook, search, setSelectedId } from '../library';
import { byComicOrder, COMIC_GROUP, COMIC_KEY, customFields, formatCustom, isComicFormat } from '../fields';
import { readComic } from '../viewer';
import { identifierOrder } from '../identifiers';
import { languageName } from '../languages';
import { toast } from '../toast';
import { devices, onDevice } from '../devices';
import { percent, progressOf, readingOf, readingWhere } from '../reading';
import { logTotals, totalsLine } from '../readingLog';
import { addFromDevice, removeFormat, removeFromDevice, sendToDevice } from '../transfer';
import { writeBookFiles } from '../writeback';
import { ConvertMenu } from './ConvertMenu';
import { Cover } from './Cover';
import { coverPalette, requestCoverColors } from '../coverColors';
import { formatSize } from '../sizes';
import { Icon } from './Icon';
import { primaryButton, secondaryButton } from '../buttons';
import { widthFlags } from '../widths';
import { keys } from '../keys';

type Props = {
  id: number;
  onClose(): void;
};

/**
 * Tells the toolbar where the panel starts (--details-w, styles.css), so the
 * books' controls stop there and don't sit over the panel as if they were
 * its own. Only while it stands beside the books: over them, in a narrow
 * window, the toolbar keeps the window's width.
 */
function besideToolbar(el: HTMLElement) {
  const root = document.documentElement;
  const over = matchMedia('(max-width: 760px)');
  const set = () => root.style.setProperty('--details-w', over.matches ? '0px' : `${el.offsetWidth}px`);
  const sized = new ResizeObserver(set);
  sized.observe(el);
  over.addEventListener('change', set);
  onCleanup(() => {
    sized.disconnect();
    over.removeEventListener('change', set);
    root.style.removeProperty('--details-w');
  });
}

const searchFor = (field: string, value: string) => search(`${field}:"${value}"`);

/** How a device file was recognized, for its tooltip. */
function foundBy(matchedBy: MatchedBy): string {
  switch (matchedBy) {
    // The open library's book id (books imported from calibre keep calibre's, so devices still know them).
    case 'uuid':
      return library()?.kind === 'magnitide' ? 'its Magnitide id' : 'its calibre id';
    case 'isbn':
      return 'ISBN';
    case 'file':
      return 'an identical file';
    case 'title':
      return 'title and author';
  }
}

// Shared styles for repeated elements.
const chips = 'flex flex-wrap gap-1.5';
const chip = 'rounded-chip bg-element px-2.5 py-[3px] text-xs text-fg';
const chipButton = `${chip} cursor-pointer hover:bg-highlight hover:text-accent`;
/** Buttons floating over the content (Edit, Close): see-through and blurred, so they stay readable over anything; solid on hover. */
const glass = 'cursor-pointer bg-element-hover/70 shadow-card ring-1 ring-line backdrop-blur-sm hover:bg-element';
const sectionLabel = 'text-[11px] font-semibold tracking-[.06em] text-muted uppercase';
/** A section below the title block: full width in the two-column layout (from 416px, see widths.ts), label then content. */
const section = 'space-y-2 group-data-wide/details:col-span-2';

export function DetailsPanel(props: Props) {
  let scroller!: HTMLDivElement;
  // Keyed on id, so switching books never shows a stale response.
  // Refetched after an edit, too (editRevision).
  const [book] = createResource(
    () => [props.id, editRevision()] as const,
    async ([id]) => {
      const b = await api.bookDetails(id);
      scroller.scrollTop = 0;
      return b;
    },
  );
  // The panel's background blends toward the cover's colours (see coverColors.ts and `cover-blend` in styles.css).
  createEffect(() => {
    const b = book();
    if (b?.hasCover) requestCoverColors([b.id]);
  });
  const palette = () => {
    const b = book();
    return b ? coverPalette(b.id, b.hasCover) : undefined;
  };

  return (
    <aside
      ref={(el) => {
        widthFlags(el, { wide: 416 });
        besideToolbar(el);
      }}
      class="group/details relative isolate flex-none animate-slide-in border-l border-line select-text max-[760px]:absolute max-[760px]:inset-y-0 max-[760px]:right-0 max-[760px]:w-[min(28rem,100%-2rem)]! max-[760px]:max-w-full! max-[760px]:shadow-lift"
      // The list keeps at least 320px beside it.
      style={{
        width: `${detailsWidth()}px`,
        'max-width': 'calc(100% - 320px)',
        '--cover-1': palette()?.[0],
        '--cover-2': palette()?.[1] ?? palette()?.[0],
        '--cover-3': palette()?.[2] ?? palette()?.[1] ?? palette()?.[0],
      }}
      aria-label="Book details"
    >
      {/* Its colour, which runs up to the window's top: the panel is a column
          of the window, as the sidebar is, and the toolbar stops at its edge
          (besideToolbar). Not while it lies over the books in a narrow
          window; there it starts under the toolbar. */}
      <div
        class="pointer-events-none absolute -top-(--topbar-h) right-0 bottom-0 -left-px -z-1 border-l border-line cover-blend max-[760px]:top-0"
        aria-hidden="true"
      />
      {/* That top strip is title bar: it drags the window. */}
      <div
        class="absolute inset-x-0 -top-(--topbar-h) h-(--topbar-h) max-[760px]:hidden"
        data-tauri-drag-region
        aria-hidden="true"
      />
      <ResizeHandle />
      <div class="h-full overflow-y-auto" ref={scroller}>
        {/* The panel's own buttons, in its top strip (down its corner while it lies over the books). */}
        <div class="absolute -top-(--topbar-h) right-2.5 z-1 flex h-(--topbar-h) flex-row-reverse items-center gap-1.5 max-[760px]:top-2.5 max-[760px]:h-auto max-[760px]:flex-col">
          <button
            class={`grid size-7 place-items-center rounded-full ${glass}`}
            title="Close (Esc)"
            onClick={() => props.onClose()}
          >
            <Icon of={X} class="text-muted" />
          </button>
          <Show when={library()?.kind === 'magnitide'}>
            <button
              class={`grid size-7 place-items-center rounded-full ${glass}`}
              title={`Edit (${keys('mod+E')})`}
              onClick={() => void openEditor(props.id)}
            >
              <Icon of={Pencil} class="text-muted" />
            </button>
          </Show>
        </div>
        <Show when={book()}>{(b) => <Details book={b()} />}</Show>
      </div>
    </aside>
  );
}

/**
 * The panel's left edge: drag to resize, double-click for the default width,
 * or focus it and use ←/→ (Shift for bigger steps). Hidden while the panel
 * overlays a narrow window.
 */
function ResizeHandle() {
  const step = (e: KeyboardEvent) => (e.shiftKey ? 64 : 16);
  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize the details panel"
      aria-valuenow={detailsWidth()}
      aria-valuemin={DETAILS_WIDTH.min}
      aria-valuemax={DETAILS_WIDTH.max}
      tabIndex={0}
      title="Drag to resize · double-click to reset"
      class="group/resize absolute inset-y-0 -left-1 z-2 w-2 cursor-col-resize outline-none max-[760px]:hidden"
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        const handle = e.currentTarget;
        handle.setPointerCapture(e.pointerId);
        handle.dataset.dragging = '';
        const startX = e.clientX;
        const startW = detailsWidth();
        // Dragging left widens the panel.
        const move = (ev: PointerEvent) => setDetailsWidth(startW + startX - ev.clientX, false);
        const end = () => {
          delete handle.dataset.dragging;
          setDetailsWidth(detailsWidth());
          handle.removeEventListener('pointermove', move);
          handle.removeEventListener('pointerup', end);
          handle.removeEventListener('pointercancel', end);
        };
        handle.addEventListener('pointermove', move);
        handle.addEventListener('pointerup', end);
        handle.addEventListener('pointercancel', end);
      }}
      onDblClick={() => setDetailsWidth(DETAILS_WIDTH.initial)}
      onKeyDown={(e) => {
        if (e.key === 'ArrowLeft') setDetailsWidth(detailsWidth() + step(e));
        else if (e.key === 'ArrowRight') setDetailsWidth(detailsWidth() - step(e));
        else if (e.key === 'Home') setDetailsWidth(DETAILS_WIDTH.min);
        else if (e.key === 'End') setDetailsWidth(DETAILS_WIDTH.max);
        else return;
        e.preventDefault();
        e.stopPropagation();
      }}
    >
      {/* The visible line: on hover, while dragging, and when focused from the keyboard. */}
      <div class="mx-auto h-full w-0.5 bg-accent opacity-0 transition-opacity group-hover/resize:opacity-60 group-focus-visible/resize:opacity-100 group-data-dragging/resize:opacity-100" />
    </div>
  );
}

function Details(props: { book: BookDetails }) {
  const b = () => props.book;
  // Reads the book's files, so it's fetched separately from the details.
  const [fileStatus] = createResource(
    () => [b().id, editRevision()] as const,
    ([id]) => api.fileMetadataStatus(id).catch(() => null),
  );
  const [writing, setWriting] = createSignal(false);
  const editable = () => library()?.kind === 'magnitide';
  /** Connected devices this book is on, with where. */
  const onDevices = () => onDevice().get(b().id) ?? [];
  /** Connected devices it isn't on. */
  const notOn = () => devices().filter((d) => !onDevices().some((o) => o.device.id === d.id));
  const stars = () => {
    const s = b().stars;
    return s ? '★'.repeat(Math.floor(s)) + (s % 1 >= 0.5 ? '½' : '') : null;
  };
  const meta = (): [string, string | null][] => [
    ['Published', b().published],
    ['Publisher', b().publisher],
    ['Added', b().added],
    ['Language', b().languages.map(languageName).join(', ') || null],
    ...b()
      .identifiers.slice()
      .sort(identifierOrder)
      .map(([k, v]): [string, string] => [k.toUpperCase(), v]),
  ];

  /** The description, unless it's missing or only empty markup. */
  const description = () => {
    const html = b().commentsHtml;
    return html && html.replace(/<[^>]*>|&nbsp;|\s/g, '') ? html : null;
  };

  return (
    // A full-height column: the details, then the folder pinned to the bottom.
    <div class="flex min-h-full flex-col">
      {/* Sections are spaced by the container (gap), not their own margins, so
        the one- and two-column layouts space them alike and hidden ones leave no gap. */}
      <div class="flex flex-col gap-6 px-7 pt-7 group-data-wide/details:grid group-data-wide/details:grid-cols-[minmax(0,2fr)_minmax(0,3fr)] group-data-wide/details:grid-rows-[repeat(5,auto)] group-data-wide/details:gap-x-7">
        {/* The cover at its own proportions, as wide as this box at most (container units, so the width
            follows the layout); a 2:3 ghost until it loads. */}
        <div class="@container w-[62%] group-data-wide/details:w-full group-data-wide/details:min-w-32">
          <div class="flex [--cover-h:150cqw] [--cover-w:100cqw]">
            <div class="relative flex overflow-hidden rounded-lg bg-element shadow-lift">
              <Cover
                id={b().id}
                title={b().title}
                authors={b().authors.join(' & ')}
                hasCover={b().hasCover}
                size="full"
                fit="contain"
              />
            </div>
          </div>
        </div>

        <div class="space-y-4.5">
          <div class="space-y-1.5">
            <h2 class="font-serif text-[22px]/[1.25] font-semibold text-balance">{b().title}</h2>
            <p class="text-sm">
              <For each={b().authors}>
                {(a, i) => (
                  <>
                    {i() > 0 && ' & '}
                    <button class="cursor-pointer text-link hover:underline" onClick={() => searchFor('author', a)}>
                      {a}
                    </button>
                  </>
                )}
              </For>
            </p>
            <Show when={credits(b().authors, b().custom)}>
              {(c) => (
                <p class="text-xs text-muted">
                  <Show when={c().writers.length}>
                    Written by <Names names={c().writers} field="author" />
                    {' · '}
                  </Show>
                  Art by <Names names={c().art} field="#artists" />
                </p>
              )}
            </Show>
            <Show when={b().series.length}>
              <div class="text-muted">
                <For each={b().series}>
                  {(s) => (
                    <p>
                      {placeIn(b().custom, s.omnibus).noun} {s.number} of{' '}
                      <button
                        class="cursor-pointer text-link hover:underline"
                        onClick={() => searchFor('series', s.name)}
                      >
                        {s.name}
                      </button>
                      <Show when={placeIn(b().custom, s.omnibus).note}>{(note) => <> · {note()}</>}</Show>
                    </p>
                  )}
                </For>
              </div>
            </Show>
            <Show when={b().collectedIn.length}>
              <p class="text-xs text-muted">
                Part of{' '}
                <For each={b().collectedIn}>
                  {(o, i) => (
                    <>
                      {i() > 0 && ', '}
                      <button class="cursor-pointer text-link hover:underline" onClick={() => setSelectedId(o.id)}>
                        {o.title}
                      </button>
                    </>
                  )}
                </For>
              </p>
            </Show>
            <Show when={stars()}>
              {(s) => (
                <div class="text-sm tracking-[1px] text-star" title={`${b().stars} of 5`}>
                  {s()}
                </div>
              )}
            </Show>
          </div>
          <dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5">
            <For each={meta().filter(([, v]) => v)}>
              {([label, value]) => (
                <>
                  <dt class="text-muted">{label}</dt>
                  <dd class="wrap-anywhere tabular-nums">{value}</dd>
                </>
              )}
            </For>
          </dl>
          {/* Shelves first (accent-tinted, since they're the user's own), then tags. */}
          <Show when={b().shelves.length}>
            <div class={chips}>
              <For each={b().shelves}>
                {(name) => (
                  <button
                    class={`${chip} inline-flex cursor-pointer items-center gap-1 bg-highlight! text-accent! hover:underline`}
                    title={`Show the shelf “${name}”`}
                    onClick={() => searchFor('shelf', name)}
                  >
                    <Icon of={SquareLibrary} size={12} />
                    {name}
                  </button>
                )}
              </For>
            </div>
          </Show>
          <Show when={b().tags.length}>
            <div class={chips}>
              <For each={b().tags}>
                {(t) => (
                  <button class={chipButton} onClick={() => searchFor('tag', t)}>
                    {t}
                  </button>
                )}
              </For>
            </div>
          </Show>
        </div>

        <Show when={b().collects.length}>
          <section class={section}>
            <div class="flex items-center gap-2">
              <h3 class={sectionLabel}>Collects</h3>
              {/* <span class={`${chip} border border-element-hover bg-element! text-muted!`}>Omnibus</span> */}
            </div>
            <ol class="list-inside list-decimal space-y-0.5 text-sm">
              <For each={b().collects}>
                {(c) => (
                  <li>
                    <button class="cursor-pointer text-link hover:underline" onClick={() => setSelectedId(c.id)}>
                      {c.title}
                    </button>
                  </li>
                )}
              </For>
            </ol>
          </section>
        </Show>

        {/* Files: formats, devices, and whether the files' own metadata (EPUB, CBZ) is out of date. */}
        <Show when={b().formats.length || devices().length || fileStatus() === 'outdated'}>
          <section class={`${section} space-y-3!`}>
            <Show when={b().formats.length}>
              <div class="space-y-2">
                <h3 class={sectionLabel}>Formats</h3>
                <div class={chips}>
                  <For each={b().formats}>
                    {(f) => (
                      <span class="group/format relative inline-flex">
                        <Show
                          when={f.present}
                          fallback={
                            <span
                              class={`${chip} text-danger line-through`}
                              title="File missing from the library folder"
                            >
                              {f.format} · {formatSize(f.size)}
                            </span>
                          }
                        >
                          <button
                            class={chipButton}
                            title={`Open the ${f.format} in its default app`}
                            onClick={() => openBook(b().id, f.format)}
                          >
                            {f.format} · {formatSize(f.size)}
                          </button>
                        </Show>
                        <Show when={library()?.kind === 'magnitide'}>
                          <button
                            class="absolute -top-1.5 -right-1.5 grid size-4.5 cursor-pointer place-items-center rounded-full bg-popover text-xs leading-none text-muted opacity-0 shadow-sm ring-1 ring-line group-hover/format:opacity-100 hover:bg-danger hover:text-on-status hover:ring-danger focus-visible:opacity-100"
                            title={`Remove the ${f.format}`}
                            aria-label={`Remove the ${f.format}`}
                            onClick={() => void removeFormat(b(), f.format)}
                          >
                            <Icon of={X} size={12} />
                          </button>
                        </Show>
                      </span>
                    )}
                  </For>
                </div>
              </div>
            </Show>
            {/* Actions on the files: read a comic (the panel's main action then), send to
              each device it isn't on (else the first is), and convert. */}
            <Show when={b().formats.length && (readable(b()) || notOn().length || editable())}>
              <div class="flex flex-wrap gap-2">
                <Show when={readable(b())}>
                  <button class={primaryButton} onClick={() => readComic(b().id)}>
                    Read
                  </button>
                </Show>
                <For each={notOn()}>
                  {(d, i) => (
                    <button
                      class={i() === 0 && !readable(b()) ? primaryButton : secondaryButton}
                      onClick={() => void sendToDevice(d, [b().id])}
                    >
                      Send to {d.name}
                    </button>
                  )}
                </For>
                <Show when={editable()}>
                  <ConvertMenu ids={[b().id]} buttonClass={secondaryButton} />
                </Show>
              </div>
            </Show>
            {/* How far you are: from the app's reader, or an e-reader syncing through the library server. */}
            <Show when={readingOf().get(b().id)}>
              {(r) => (
                <p class="flex items-center gap-2 text-xs text-muted">
                  <span
                    class="font-medium whitespace-nowrap"
                    classList={{ 'text-success': r().status === 'read', 'text-fg': r().status === 'reading' }}
                  >
                    {r().status === 'read' ? 'Read' : 'Reading'}
                  </span>
                  <Show when={progressOf(r())}>
                    {(p) => (
                      <>
                        <span
                          class="h-1.5 w-20 flex-none overflow-hidden rounded-full bg-line"
                          role="progressbar"
                          aria-valuenow={Math.round(p() * 100)}
                          aria-valuemin={0}
                          aria-valuemax={100}
                        >
                          <span class="block h-full rounded-full bg-accent" style={{ width: percent(p()) }} />
                        </span>
                        <span class="tabular-nums">{percent(p())}</span>
                      </>
                    )}
                  </Show>
                  <span class="min-w-0 truncate">{readingWhere(r())}</span>
                </p>
              )}
            </Show>
            {/* How long it's been read for, from the reading log. */}
            <Show when={logTotals().get(b().id)}>
              {(t) => (
                <p class="text-xs text-muted">
                  <Show when={readingPageShown()} fallback={totalsLine(t())}>
                    <button
                      class="cursor-pointer hover:text-link hover:underline"
                      title="Show the Reading page"
                      onClick={() => setPage('reading')}
                    >
                      {totalsLine(t())}
                    </button>
                  </Show>
                </p>
              )}
            </Show>
            <Show when={onDevices().length}>
              <div class="space-y-1 text-xs">
                <For each={onDevices()}>
                  {(o) => (
                    <p
                      class="flex items-center gap-1.5 text-muted"
                      title={`${o.hit.path}\nFound by ${foundBy(o.hit.matchedBy)}`}
                    >
                      <span class="font-medium whitespace-nowrap text-success">On {o.device.name}</span>
                      <span class="min-w-0 truncate">{o.hit.path}</span>
                      <Show when={o.hit.newFormat && editable()}>
                        <button
                          class="ml-0.5 cursor-pointer whitespace-nowrap text-link hover:underline"
                          title={`Copy the ${o.hit.format} on ${o.device.name} into the library`}
                          onClick={() => void addFromDevice(o.device, [o.hit.path])}
                        >
                          Add {o.hit.format}
                        </button>
                      </Show>
                      <button
                        class="ml-0.5 cursor-pointer whitespace-nowrap text-link hover:underline"
                        onClick={() => void removeFromDevice(o.device, [b().id])}
                      >
                        Remove
                      </button>
                    </p>
                  )}
                </For>
              </div>
            </Show>
            <Show when={fileStatus() === 'outdated'}>
              <p class="rounded-control border border-line bg-bg/50 p-2 text-xs text-muted">
                The book file’s built-in metadata differs from the library.{' '}
                <button
                  class="cursor-pointer text-link hover:underline disabled:opacity-60"
                  disabled={writing()}
                  title="Write the library’s metadata into the book’s EPUB (with its cover) or CBZ (as ComicInfo.xml), for e-readers and other apps"
                  onClick={async () => {
                    setWriting(true);
                    await writeBookFiles(b().id);
                    setWriting(false);
                  }}
                >
                  {writing() ? 'Writing…' : 'Write to file'}
                </button>
              </p>
            </Show>
          </section>
        </Show>

        {/* A comic's fields under their own heading; the field marking it as one goes without saying. */}
        <Show when={b().custom.filter((c) => inComicGroup(c.key) && c.key !== COMIC_KEY).length}>
          <section class={section}>
            <h3 class={sectionLabel}>Comic</h3>
            <CustomValues
              items={b()
                .custom.filter((c) => inComicGroup(c.key) && c.key !== COMIC_KEY)
                .sort((x, y) => byComicOrder(x.key, y.key))}
            />
          </section>
        </Show>
        <Show when={b().custom.filter((c) => !inComicGroup(c.key)).length}>
          <section class={section}>
            <h3 class={sectionLabel}>Custom fields</h3>
            <CustomValues items={b().custom.filter((c) => !inComicGroup(c.key))} />
          </section>
        </Show>

        <section class={section}>
          <h3 class={sectionLabel}>Description</h3>
          <Show when={description()} fallback={<p class="text-sm text-faint italic">No description available.</p>}>
            {(html) => (
              // Sanitized in Rust (ammonia). Links never navigate the app window.
              <div
                class="comments-html font-serif text-sm/[1.6]"
                innerHTML={html()}
                onClick={(e) => {
                  if ((e.target as Element).closest('a')) e.preventDefault();
                }}
              />
            )}
          </Show>
        </section>
      </div>

      {/* Where the book's files are: at the bottom of the panel however short the details. */}
      <div class="mt-auto px-7 pt-6 pb-7">
        <button
          class="cursor-pointer text-xs text-link hover:underline"
          onClick={() => api.revealBook(b().id).catch((err) => toast(errorMessage(err), { error: true }))}
        >
          Show in {fileManagerName}
        </button>
        <p class="mt-1 text-[11px] [overflow-wrap:anywhere] text-faint">{b().folder}</p>
      </div>
    </div>
  );
}

/**
 * What a book's number in its series counts, by its comic Format: "Issue 17",
 * "Volume 3", "Annual 1", "Book 1" (plural for an omnibus range); "Book" for a
 * book that isn't a comic. A collected edition's range is the issues it
 * collects, with its format as a note: "Issues 13–18 of Saga · TPB".
 */
function placeIn(custom: CustomDetail[], range: boolean): { noun: string; note?: string } {
  if (!comic(custom)) return { noun: range ? 'Books' : 'Book' };
  const format = custom.find((c) => c.key === 'format' && inComicGroup(c.key))?.value;
  const noun = (one: string, many: string) => (range ? many : one);
  switch (format) {
    case 'Annual':
      return { noun: noun('Annual', 'Annuals') };
    case 'Special':
      return { noun: noun('Special', 'Specials') };
    case 'One-Shot':
    case 'Graphic Novel':
      return { noun: noun('Book', 'Books') };
    case 'TPB':
    case 'Hardcover':
    case 'Omnibus':
      return range ? { noun: 'Issues', note: format } : { noun: 'Volume' };
    case 'Manga Volume':
      return { noun: noun('Volume', 'Volumes') };
    default:
      return { noun: noun('Issue', 'Issues') };
  }
}

/** Whether the viewer can read the book: it has a CBZ, CB7 or CBR. */
const readable = (b: BookDetails) => b.formats.some((f) => isComicFormat(f.format));

/** Whether a book is a comic: marked as one, or with comic fields filled. */
const comic = (custom: CustomDetail[]) =>
  custom.some((c) => inComicGroup(c.key) && (c.key !== COMIC_KEY || c.value === 'true'));

/**
 * Who wrote a comic and who drew it, for the line under its authors: the art
 * team (artists, inkers) and the authors who aren't in it. None for a book that
 * isn't a comic, or a comic with no art credits.
 */
function credits(authors: string[], custom: CustomDetail[]): { writers: string[]; art: string[] } | null {
  if (!comic(custom)) return null;
  const names = (key: string) =>
    custom
      .find((c) => c.key === key && inComicGroup(key))
      ?.value.split(', ')
      .filter(Boolean) ?? [];
  const art: string[] = [];
  for (const name of [...names('artists'), ...names('inkers')]) {
    if (!art.some((a) => a.toLowerCase() === name.toLowerCase())) art.push(name);
  }
  if (!art.length) return null;
  const writers = authors.filter((a) => !art.some((n) => n.toLowerCase() === a.toLowerCase()));
  return { writers, art };
}

/** Names joined with "&", each a search for books with it in `field`. */
function Names(props: { names: string[]; field: string }) {
  return (
    <For each={props.names}>
      {(name, i) => (
        <>
          {i() > 0 && ' & '}
          <button class="cursor-pointer hover:text-link hover:underline" onClick={() => searchFor(props.field, name)}>
            {name}
          </button>
        </>
      )}
    </For>
  );
}

/** Whether a field is one of the comic fields. */
const inComicGroup = (key: string) => customFields().some((f) => f.key === key && f.group === COMIC_GROUP);

/** Custom fields' values, as name–value rows. */
function CustomValues(props: { items: CustomDetail[] }) {
  return (
    <dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5">
      <For each={props.items}>
        {(c) => (
          <>
            <dt class="text-muted">{c.name}</dt>
            <Switch fallback={<dd class="[overflow-wrap:anywhere]">{formatCustom(c.kind, c.value, c.key)}</dd>}>
              <Match when={c.kind === 'rating'}>
                <dd class="tracking-[1px] text-star" title={`${Number(c.value) / 2} of 5`}>
                  {'★'.repeat(Math.floor(Number(c.value) / 2))}
                  {Number(c.value) % 2 ? '½' : ''}
                </dd>
              </Match>
              <Match when={c.kind === 'longText'}>
                {/* Sanitized in Rust, like the description. */}
                <dd class="comments-html font-serif" innerHTML={c.value} />
              </Match>
            </Switch>
          </>
        )}
      </For>
    </dl>
  );
}
