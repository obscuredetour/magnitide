import { Show } from 'solid-js';
import ChartNoAxesColumn from 'lucide-solid/icons/chart-no-axes-column';
import Library from 'lucide-solid/icons/library';
import PanelLeft from 'lucide-solid/icons/panel-left';

import { keys } from '../keys';
import { page, readingPageShown, setPage, setSidebarOpen, sidebarOpen } from '../view';
import { Icon } from './Icon';

/** Shows or hides the sidebar. Always on screen: at the sidebar's top, or the toolbar's start without it. */
export function SidebarToggle() {
  return (
    <button
      class="grid size-7 flex-none place-items-center rounded-control text-muted hover:bg-hover hover:text-fg"
      aria-pressed={sidebarOpen()}
      title={sidebarOpen() ? 'Hide sidebar' : 'Show sidebar'}
      aria-label="Sidebar"
      onClick={() => setSidebarOpen(!sidebarOpen())}
    >
      <Icon of={PanelLeft} size={16} />
    </button>
  );
}

const segment =
  'grid h-[26px] w-8 place-items-center rounded-inset text-muted hover:text-fg aria-pressed:bg-popover aria-pressed:text-fg aria-pressed:shadow-card';

/** The library's books, or the Reading page; gone when that page is turned off (Settings › Appearance). */
export function PageSwitcher() {
  return (
    <Show when={readingPageShown()}>
      <div class="flex flex-none rounded-control bg-element p-0.5" role="group" aria-label="Page">
        <button
          class={segment}
          aria-pressed={page() === 'library'}
          aria-label="Library"
          title="Library: your books"
          onClick={() => setPage('library')}
        >
          <Icon of={Library} />
        </button>
        <button
          class={segment}
          aria-pressed={page() === 'reading'}
          aria-label="Reading"
          title={`Reading: when you read and for how long (${keys('mod+3')})`}
          onClick={() => setPage('reading')}
        >
          <Icon of={ChartNoAxesColumn} />
        </button>
      </div>
    </Show>
  );
}
