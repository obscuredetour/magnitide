import { For, Show } from 'solid-js';
import ChevronDown from 'lucide-solid/icons/chevron-down';
import ChevronsUpDown from 'lucide-solid/icons/chevrons-up-down';
import LibraryBig from 'lucide-solid/icons/library-big';

import { api, errorMessage, fileManagerName, type LibraryKind } from '../api';
import { chooseLibrary, createLibrary, library, openLibrary, recentLibraries } from '../library';
import { startImport } from '../importer';
import { chooseAndAddBooks } from '../adder';
import { toast } from '../toast';
import { menuAbove, sidebarRow, statusButton, toolbarButton } from '../buttons';
import { Menu, MenuItem, MenuLabel, MenuSeparator } from './Menu';
import { Icon } from './Icon';

/** What kind of library it is: Magnitide's own, or a calibre one (read-only). */
function KindBadge(props: { kind: LibraryKind; class?: string }) {
  return (
    <span
      class={`flex-none rounded-chip px-2 py-px text-[11px] font-medium ${props.class ?? ''}`}
      classList={{
        'bg-accent/15 text-accent': props.kind === 'magnitide',
        'bg-element text-muted': props.kind === 'calibre',
      }}
      title={
        props.kind === 'magnitide'
          ? 'A Magnitide library'
          : 'A calibre library, opened read-only. Import it to make changes.'
      }
    >
      {props.kind === 'magnitide' ? 'Magnitide' : 'calibre · read-only'}
    </span>
  );
}

/**
 * The open library, and a menu to switch to another. It lives at the
 * sidebar's foot; in the status bar while the sidebar is hidden; and in the
 * toolbar when no library is open (there's neither then).
 */
export function LibraryMenu(props: { where: 'sidebar' | 'status' | 'toolbar' }) {
  const others = () => recentLibraries().filter((r) => r.path !== library()?.path);
  const buttonClass = () =>
    ({
      sidebar: sidebarRow,
      status: `max-w-56 text-fg ${statusButton}`,
      toolbar: `flex max-w-56 min-w-0 gap-1.5 px-2 ${toolbarButton}`,
    })[props.where];

  const showFolder = async () => {
    try {
      await api.showLibraryFolder();
    } catch (err) {
      toast(errorMessage(err), { error: true });
    }
  };

  return (
    <Menu
      label="Library"
      title={library()?.path ?? 'Open a library'}
      class="min-w-0"
      buttonClass={buttonClass()}
      panelClass={`w-80 ${props.where === 'toolbar' ? '' : menuAbove}`}
      button={
        <>
          <Show when={props.where === 'sidebar'}>
            <Icon of={LibraryBig} class="flex-none text-muted" />
          </Show>
          <span class="min-w-0 truncate font-semibold" classList={{ 'flex-1': props.where === 'sidebar' }}>
            {library()?.name ?? 'Magnitide'}
          </span>
          <Icon of={props.where === 'toolbar' ? ChevronDown : ChevronsUpDown} size={12} class="flex-none text-muted" />
        </>
      }
    >
      <Show when={library()}>
        {(lib) => (
          <>
            <div class="px-2.5 pt-1 pb-2">
              <div class="flex items-center justify-between gap-3">
                <span class="truncate font-semibold" title={lib().path}>
                  {lib().name}
                </span>
                <KindBadge kind={lib().kind} />
              </div>
              <div class="truncate text-xs text-muted" title={lib().path}>
                {lib().path}
              </div>
              <div class="mt-0.5 text-xs text-faint">
                {lib().bookCount.toLocaleString()} books · loaded in {lib().loadMs} ms
              </div>
            </div>
            <Show when={lib().kind === 'magnitide'}>
              <MenuItem onSelect={() => void chooseAndAddBooks()}>Add Books…</MenuItem>
            </Show>
            <Show when={lib().kind === 'calibre'}>
              <MenuItem onSelect={() => void startImport()}>Import into a Magnitide Library…</MenuItem>
            </Show>
            <MenuItem onSelect={() => void showFolder()}>Show in {fileManagerName}</MenuItem>
            <MenuSeparator />
          </>
        )}
      </Show>
      <Show when={others().length}>
        <MenuLabel>Recent</MenuLabel>
        <For each={others()}>
          {(r) => (
            <MenuItem onSelect={() => void openLibrary(r.path)} title={r.path}>
              <span class="truncate">{r.name}</span>
              <Show when={r.kind}>{(kind) => <KindBadge kind={kind()} class="ml-auto" />}</Show>
            </MenuItem>
          )}
        </For>
        <MenuSeparator />
      </Show>
      <MenuItem onSelect={() => void chooseLibrary()}>Open Another Library…</MenuItem>
      <MenuItem onSelect={() => void createLibrary()}>New Library…</MenuItem>
    </Menu>
  );
}
