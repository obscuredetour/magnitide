import { createResource, For, Show } from 'solid-js';
import Check from 'lucide-solid/icons/check';
import CircleAlert from 'lucide-solid/icons/circle-alert';
import Clock from 'lucide-solid/icons/clock';
import LoaderCircle from 'lucide-solid/icons/loader-circle';
import Settings from 'lucide-solid/icons/settings';

import { shownItems } from '../devices';
import { clearJobs, type Job, jobs, markJobsSeen, runningJob, unseenFailures } from '../jobs';
import { api } from '../api';
import { editRevision, library } from '../library';
import { formatSize } from '../sizes';
import { plural } from '../writeback';
import { statusIcon } from '../buttons';
import { keys } from '../keys';
import { sidebarShown } from '../shell';
import { ThemeMenu } from './ThemeMenu';
import { DeviceMenu } from './DeviceMenu';
import { Icon } from './Icon';
import { LibraryMenu } from './LibraryMenu';
import { Menu, MenuItem, MenuLabel, MenuSeparator } from './Menu';

/** Detail lines shown per job; the rest are counted. */
const DETAIL_LINES = 20;

/**
 * The bar along the bottom: how many books are shown and the library's totals, what's running, this
 * session's activity, and the app's own controls (theme, settings).
 */
export function StatusBar(props: { onOpenSettings(): void }) {
  const total = () => library()?.bookCount ?? 0;
  /** Whether a search, shelf or filter has narrowed what shows. */
  const narrowed = () => shownItems().length !== total();
  const count = () => {
    const books = total() === 1 ? 'book' : 'books';
    return narrowed()
      ? `${shownItems().length.toLocaleString()} of ${total().toLocaleString()} ${books}`
      : `${total().toLocaleString()} ${books}`;
  };
  // The library's totals. They follow the catalog: opening, adding and
  // deleting (library) and edits (editRevision), as devices.ts does.
  const [stats] = createResource(
    () => [library(), editRevision()] as const,
    ([lib]) => (lib ? api.libraryStats().catch(() => null) : null),
  );
  const totals = () => {
    const s = stats();
    return s
      ? `${plural(s.authors, 'author', 'authors')} · ${plural(s.series, 'series', 'series')} · ${formatSize(s.totalBytes)}`
      : '';
  };
  const formats = () =>
    stats()
      ?.formats.map((f) => `${f.format} ${f.count.toLocaleString()}`)
      .join('\n') ?? '';
  /**
   * The whole library's totals sit beside the count only while the count is
   * the whole library's: beside "12 of 105 books" they'd read as the 12's.
   * Then they're in the count's tooltip, with the formats.
   */
  const tooltip = () =>
    [narrowed() && totals() ? `In the library: ${totals()}` : '', formats()].filter(Boolean).join('\n');
  return (
    <footer class="fixed right-0 bottom-0 left-(--side-w) z-10 flex h-(--statusbar-h) items-center gap-3 border-t border-line bg-bg pr-2 pl-4 text-xs text-muted">
      {/* The sidebar's foot has the library; without the sidebar, here. */}
      <Show when={!sidebarShown()}>
        <div class="-mr-1.5 -ml-1.5 flex min-w-0 items-center">
          <LibraryMenu where="status" />
        </div>
      </Show>
      <span class="flex min-w-0 gap-1.5 font-sans text-[12.5px] whitespace-nowrap tabular-nums" title={tooltip()}>
        <span>{count()}</span>
        {/* The first to go in a narrow window. */}
        <Show when={!narrowed() && totals()}>
          <span class="truncate text-faint max-[900px]:hidden" aria-label="Library totals">
            · {totals()}
          </span>
        </Show>
      </span>
      <div class="ml-auto flex min-w-0 items-center gap-2">
        <Show when={!sidebarShown()}>
          <DeviceMenu where="status" />
        </Show>
        <Show when={runningJob()}>
          {(job) => (
            <span class="flex min-w-0 items-center gap-1.5" role="status">
              <Icon of={LoaderCircle} size={12} class="animate-spin" />
              <span class="truncate">{job().status}</span>
            </span>
          )}
        </Show>
        <ActivityMenu />
        {/* The app's own, which aren't any page's: how it looks, and its settings. */}
        <div class="flex items-center">
          <ThemeMenu />
          <button
            class={statusIcon}
            title={`Settings (${keys('mod+,')})`}
            aria-label="Settings"
            onClick={() => props.onOpenSettings()}
          >
            <Icon of={Settings} />
          </button>
        </div>
      </div>
    </footer>
  );
}

function ActivityMenu() {
  const finished = () => jobs().filter((j) => j.state !== 'running').length;
  return (
    <Menu
      label="Activity"
      iconOnly
      align="end"
      onOpen={markJobsSeen}
      buttonClass="flex h-5 cursor-pointer items-center gap-1 rounded-control px-1.5 hover:bg-hover hover:text-fg aria-expanded:bg-hover"
      panelClass="w-96 top-auto! bottom-full mb-1.5"
      button={
        <>
          <Icon of={Clock} size={12} />
          <Show when={unseenFailures()}>
            <span class="rounded-chip bg-danger px-1 text-[10px] font-semibold text-on-status tabular-nums">
              {unseenFailures()}
            </span>
          </Show>
        </>
      }
    >
      <MenuLabel>This session</MenuLabel>
      <div class="max-h-[min(420px,60vh)] overflow-y-auto select-text">
        <For
          each={jobs()}
          fallback={
            <p class="px-2.5 py-1.5 text-xs text-muted">
              Nothing yet. Sending, converting, adding and deleting books are listed here until you quit.
            </p>
          }
        >
          {(job) => <JobRow job={job} />}
        </For>
      </div>
      <Show when={finished()}>
        <MenuSeparator />
        <MenuItem onSelect={clearJobs}>Clear History</MenuItem>
      </Show>
    </Menu>
  );
}

function JobRow(props: { job: Job }) {
  const j = () => props.job;
  const time = () => j().started.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  const more = () => j().details.length - DETAIL_LINES;
  return (
    <div class="flex gap-2 px-2.5 py-1.5">
      <span
        class="mt-px"
        classList={{
          'text-danger': j().state === 'failed',
          'text-success': j().state === 'done',
          'text-muted': j().state === 'running',
        }}
      >
        <Show when={j().state === 'running'} fallback={<Icon of={j().state === 'failed' ? CircleAlert : Check} />}>
          <Icon of={LoaderCircle} class="animate-spin" />
        </Show>
      </span>
      <div class="min-w-0 flex-1">
        <div class="flex items-baseline justify-between gap-2">
          <span class="truncate font-medium">{j().title}</span>
          <span class="flex-none text-[11px] text-faint tabular-nums">{time()}</span>
        </div>
        <p class="text-xs break-words text-muted">{j().status}</p>
        <Show when={j().details.length}>
          <ul class="mt-1 space-y-0.5 text-[11px] break-words text-faint">
            <For each={j().details.slice(0, DETAIL_LINES)}>{(line) => <li>{line}</li>}</For>
            <Show when={more() > 0}>
              <li>and {more().toLocaleString()} more</li>
            </Show>
          </ul>
        </Show>
      </div>
    </div>
  );
}
