// Plugins' menus: Magnitide's own library actions first (one submenu per
// plugin, or its one item), then GUI calibre plugins' menus as calibre
// shows them on its toolbar. In the book menu (for the books it was opened
// on) and as the sidebar's Plugins section (for the selection, even if
// empty).

import { createSignal, For, type JSX, onMount, Show } from 'solid-js';
import ChevronRight from 'lucide-solid/icons/chevron-right';
import Puzzle from 'lucide-solid/icons/puzzle';
import Settings2 from 'lucide-solid/icons/settings-2';

import type { NativeMenuItem, NativePlugin, PluginMenu, PluginMenuItem } from '../api';
import { sidebarRow } from '../buttons';
import { items, library, query, selectedIds } from '../library';
import { storage } from '../storage';
import { page } from '../view';
import {
  guiPlugins,
  hasPluginMenus,
  loadPluginMenus,
  nativeActions,
  pluginMenus,
  runNativeAction,
  runPlugin,
} from '../plugins';
import { Icon } from './Icon';
import { ContextMenu, MenuItem, MenuLabel, MenuSeparator, SubMenu } from './Menu';

/** Every plugin's menu, for the books `ids` gives when an item is chosen. calibre's load (starting calibre) when first shown. */
export function PluginItems(props: { ids(): number[] }) {
  return (
    <>
      <For each={nativeActions()}>{(p) => <NativeActionItems plugin={p} ids={props.ids} />}</For>
      <Show when={guiPlugins().length}>
        <Show when={nativeActions().length}>
          <MenuSeparator />
        </Show>
        <CalibrePluginItems ids={props.ids} />
      </Show>
    </>
  );
}

/** A library action's menu: its items, in a submenu when there are several (unless `flat`: the menu is already its own). */
function NativeActionItems(props: { plugin: NativePlugin; ids(): number[]; flat?: boolean }) {
  const run = (item: NativeMenuItem) => void runNativeAction(props.plugin, item, props.ids());
  const disabled = (item: NativeMenuItem) => item.needsSelection && props.ids().length === 0;
  return (
    <Show
      when={props.plugin.handles.menu.length > 1 && !props.flat}
      fallback={
        <For each={props.plugin.handles.menu}>
          {(item) => (
            <MenuItem disabled={disabled(item)} onSelect={() => run(item)}>
              {item.text}
            </MenuItem>
          )}
        </For>
      }
    >
      <SubMenu label={props.plugin.manifest.name}>
        <For each={props.plugin.handles.menu}>
          {(item) => (
            <MenuItem disabled={disabled(item)} onSelect={() => run(item)}>
              {item.text}
            </MenuItem>
          )}
        </For>
      </SubMenu>
    </Show>
  );
}

/** GUI calibre plugins' menus. */
function CalibrePluginItems(props: { ids(): number[] }) {
  onMount(() => {
    if (!pluginMenus()) void loadPluginMenus();
  });
  const run = (menu: PluginMenu, item: PluginMenuItem | null, texts: string[]) =>
    void runPlugin(menu, item, texts, props.ids(), query());
  return (
    <Show
      when={pluginMenus()}
      fallback={
        <MenuItem disabled onSelect={() => {}}>
          Starting calibre plugins…
        </MenuItem>
      }
    >
      {(m) => (
        <>
          <For each={m().errors}>
            {(e) => (
              <MenuItem disabled title={e} onSelect={() => {}}>
                <span class="max-w-72 truncate">{e}</span>
              </MenuItem>
            )}
          </For>
          <For each={m().menus}>
            {(menu) => (
              <Show
                when={menu.items.length}
                fallback={<MenuItem onSelect={() => run(menu, null, [])}>{menu.text}</MenuItem>}
              >
                <SubMenu label={menu.text}>
                  <Show when={menu.main}>
                    <MenuItem onSelect={() => run(menu, null, [])}>{menu.text}</MenuItem>
                    <MenuSeparator />
                  </Show>
                  <PluginMenuItems items={menu.items} texts={[]} run={(item, texts) => run(menu, item, texts)} />
                </SubMenu>
              </Show>
            )}
          </For>
          <Show when={!m().menus.length && !m().errors.length}>
            <MenuLabel>No plugin menus</MenuLabel>
          </Show>
        </>
      )}
    </Show>
  );
}

function PluginMenuItems(props: {
  items: PluginMenuItem[];
  texts: string[];
  run(item: PluginMenuItem, texts: string[]): void;
}) {
  return (
    <For each={props.items}>
      {(item) => (
        <Show when={!item.separator} fallback={<MenuSeparator />}>
          <Show
            when={item.children.length}
            fallback={
              <MenuItem
                disabled={!item.enabled}
                checked={item.checkable ? item.checked : undefined}
                checkbox={item.checkable}
                onSelect={() => props.run(item, [...props.texts, item.text])}
              >
                {item.text}
              </MenuItem>
            }
          >
            <SubMenu label={item.text} disabled={!item.enabled}>
              <PluginMenuItems items={item.children} texts={[...props.texts, item.text]} run={props.run} />
            </SubMenu>
          </Show>
        </Show>
      )}
    </For>
  );
}

/**
 * The selected books in list order, read when an action is chosen. None
 * while the Reading page shows: the books aren't on screen to have chosen.
 */
const selection = () => {
  if (page() !== 'library') return [];
  const chosen = selectedIds();
  return items()
    .filter((b) => chosen.has(b.id))
    .map((b) => b.id);
};

/** A plugin's row in the sidebar: an action that runs, or (`menu`) a menu that opens beside it. */
function PluginRow(props: {
  text: string;
  title?: string;
  disabled?: boolean;
  menu?: boolean;
  onPick(at: DOMRect): void;
}) {
  return (
    <button
      class={`${sidebarRow} disabled:text-faint disabled:hover:bg-transparent`}
      disabled={props.disabled}
      title={props.title}
      aria-haspopup={props.menu ? 'menu' : undefined}
      onClick={(e) => props.onPick(e.currentTarget.getBoundingClientRect())}
    >
      <Icon of={Puzzle} class="flex-none text-muted" />
      <span class="min-w-0 flex-1 truncate">{props.text}</span>
      <Show when={props.menu}>
        <Icon of={ChevronRight} size={12} class="flex-none text-faint" />
      </Show>
    </button>
  );
}

/**
 * The sidebar's Plugins section: what the installed plugins do, a click
 * away, for the selected books. A plugin with one action is a row that runs
 * it; one with several opens its menu beside the row. calibre's GUI plugins
 * are one row until their menus have loaded (which starts calibre), then a
 * row each, as calibre gives each a toolbar button. Shown when a plugin with
 * a menu is on and the library is a Magnitide one.
 */
export function PluginsSection(props: { onManage(): void }) {
  const [open, setOpen] = createSignal(storage.get('pluginsSection') !== 'closed');
  const toggle = () => {
    setOpen(!open());
    storage.set('pluginsSection', open() ? 'open' : 'closed');
  };
  /** The menu that's open beside a row, and what it holds. */
  const [menu, setMenu] = createSignal<{ x: number; y: number; label: string; items: () => JSX.Element } | null>(null);
  const beside = (at: DOMRect, label: string, items: () => JSX.Element) =>
    setMenu({ x: at.right + 6, y: at.top - 4, label, items });
  const count = () => selection().length;
  const needs = (item: NativeMenuItem) => item.needsSelection && count() === 0;
  const runCalibre = (m: PluginMenu, item: PluginMenuItem | null, texts: string[]) =>
    void runPlugin(m, item, texts, selection(), query());

  return (
    <Show when={hasPluginMenus() && library()?.kind === 'magnitide'}>
      <div class="flex items-center">
        <button
          class="flex flex-1 cursor-default items-center gap-1 px-2 pt-3 pb-1 text-left text-[11px] font-semibold tracking-[.06em] text-muted uppercase hover:text-fg"
          aria-expanded={open()}
          title={count() ? `For the ${count().toLocaleString()} selected` : 'Nothing selected'}
          onClick={toggle}
        >
          Plugins
          <Icon of={ChevronRight} size={12} class={`transition-transform ${open() ? 'rotate-90' : ''}`} />
        </button>
        <button
          class="mt-2 grid size-6 cursor-pointer place-items-center rounded-control text-muted hover:bg-hover hover:text-fg"
          title="Manage plugins"
          aria-label="Manage plugins"
          onClick={() => props.onManage()}
        >
          <Icon of={Settings2} />
        </button>
      </div>
      <Show when={open()}>
        <div class="max-h-44 overflow-y-auto">
          <For each={nativeActions()}>
            {(p) => (
              <Show
                when={p.handles.menu.length > 1}
                fallback={
                  <For each={p.handles.menu}>
                    {(item) => (
                      <PluginRow
                        text={item.text}
                        title={needs(item) ? `${p.manifest.name}: select books first` : p.manifest.name}
                        disabled={needs(item)}
                        onPick={() => void runNativeAction(p, item, selection())}
                      />
                    )}
                  </For>
                }
              >
                <PluginRow
                  text={p.manifest.name}
                  menu
                  onPick={(at) =>
                    beside(at, p.manifest.name, () => <NativeActionItems plugin={p} ids={selection} flat />)
                  }
                />
              </Show>
            )}
          </For>
          <Show when={guiPlugins().length}>
            <Show
              when={pluginMenus()}
              fallback={
                <PluginRow
                  text="calibre Plugins"
                  title={guiPlugins().join(', ')}
                  menu
                  onPick={(at) => beside(at, 'calibre plugins', () => <CalibrePluginItems ids={selection} />)}
                />
              }
            >
              {(m) => (
                <For each={m().menus}>
                  {(pm) => (
                    <PluginRow
                      text={pm.text}
                      title={pm.plugin}
                      menu={pm.items.length > 0}
                      onPick={(at) =>
                        pm.items.length
                          ? beside(at, pm.text, () => (
                              <>
                                <Show when={pm.main}>
                                  <MenuItem onSelect={() => runCalibre(pm, null, [])}>{pm.text}</MenuItem>
                                  <MenuSeparator />
                                </Show>
                                <PluginMenuItems
                                  items={pm.items}
                                  texts={[]}
                                  run={(item, texts) => runCalibre(pm, item, texts)}
                                />
                              </>
                            ))
                          : runCalibre(pm, null, [])
                      }
                    />
                  )}
                </For>
              )}
            </Show>
          </Show>
        </div>
      </Show>
      <Show when={menu()}>
        {(m) => (
          <ContextMenu label={m().label} x={m().x} y={m().y} onClose={() => setMenu(null)}>
            <MenuLabel>
              {m().label} · {count() ? `${count().toLocaleString()} selected` : 'nothing selected'}
            </MenuLabel>
            {m().items()}
          </ContextMenu>
        )}
      </Show>
    </Show>
  );
}
