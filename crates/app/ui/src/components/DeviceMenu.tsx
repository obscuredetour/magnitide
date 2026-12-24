import { For, Show } from 'solid-js';
import Tablet from 'lucide-solid/icons/tablet';

import { api, type DeviceInfo, errorMessage, fileManagerName } from '../api';
import { deviceFilter, devices, ejectDevice, rescanDevice, setDeviceFilter } from '../devices';
import { library } from '../library';
import { shelves } from '../shelves';
import { chooseFromDevice, newOnDevice, restoreKindleCovers, syncDeviceShelves } from '../transfer';
import { toast } from '../toast';
import { menuAbove, sidebarRow, statusButton } from '../buttons';
import { Menu, MenuItem, MenuLabel, MenuSeparator } from './Menu';
import { Icon } from './Icon';

function formatBytes(bytes: number): string {
  return bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.round(bytes / 1e6)} MB`;
}

function DeviceIcon() {
  return <Icon of={Tablet} />;
}

/**
 * The connected e-readers: which books are on them, and a filter to show just
 * those. A row of the sidebar (under its own heading), or in the status bar
 * while the sidebar is hidden.
 */
export function DeviceMenu(props: { where: 'sidebar' | 'status' }) {
  const side = () => props.where === 'sidebar';
  const label = () => {
    const list = devices();
    return list.length === 1 ? list[0]!.name : `${list.length} devices`;
  };
  const onCount = () => new Set(devices().flatMap((d) => d.hits.map((h) => h.bookId))).size;

  return (
    <Show when={devices().length}>
      <Show when={side()}>
        <div class="px-2 pt-3 pb-1 text-[11px] font-semibold tracking-[.06em] text-muted uppercase">Devices</div>
      </Show>
      <Menu
        label="Devices"
        title={`${label()}: ${onCount().toLocaleString()} books from this library`}
        class="min-w-0"
        align={side() ? 'start' : 'end'}
        buttonClass={side() ? sidebarRow : statusButton}
        panelClass={`w-80 ${menuAbove}`}
        button={
          <>
            <span
              class="flex-none"
              classList={{ 'text-success': deviceFilter() === 'all', 'text-accent': deviceFilter() !== 'all' }}
            >
              <DeviceIcon />
            </span>
            <span class="min-w-0 truncate" classList={{ 'flex-1': side() }}>
              {label()}
            </span>
            <Show when={deviceFilter() !== 'all'}>
              <span class="flex-none rounded-chip bg-accent/15 px-1.5 text-[11px] font-medium text-accent">
                filtered
              </span>
            </Show>
            <span class="flex-none whitespace-nowrap tabular-nums" classList={{ 'text-xs text-faint': side() }}>
              {onCount().toLocaleString()}
            </span>
          </>
        }
      >
        <For each={devices()}>{(d) => <DeviceSection device={d} />}</For>
        <MenuSeparator />
        <MenuLabel>Show</MenuLabel>
        <MenuItem checked={deviceFilter() === 'all'} onSelect={() => setDeviceFilter('all')}>
          All books
        </MenuItem>
        <MenuItem checked={deviceFilter() === 'on'} onSelect={() => setDeviceFilter('on')}>
          Books on a device
        </MenuItem>
        <MenuItem checked={deviceFilter() === 'off'} onSelect={() => setDeviceFilter('off')}>
          Books not on a device
        </MenuItem>
      </Menu>
    </Show>
  );
}

function DeviceSection(props: { device: DeviceInfo }) {
  const d = () => props.device;
  const books = () => new Set(d().hits.map((h) => h.bookId)).size;
  const missing = () => newOnDevice(d()).formats.length;
  const reveal = async () => {
    try {
      await api.revealDevice(d().id);
    } catch (err) {
      toast(errorMessage(err), { error: true });
    }
  };
  return (
    <>
      <div class="px-2.5 pt-1.5 pb-1">
        <div class="font-semibold">{d().name}</div>
        <div class="text-xs text-muted">
          {books().toLocaleString()} {books() === 1 ? 'book' : 'books'} from this library
          <Show when={d().unmatched.length}>
            {' '}
            · {d().unmatched.length.toLocaleString()} other {d().unmatched.length === 1 ? 'file' : 'files'}
          </Show>
          <Show when={missing()}>
            {' '}
            · {missing().toLocaleString()} new {missing() === 1 ? 'format' : 'formats'}
          </Show>
          <Show when={d().freeBytes !== null && d().totalBytes !== null}>
            <br />
            {formatBytes(d().freeBytes!)} free of {formatBytes(d().totalBytes!)}
          </Show>
        </div>
      </div>
      <Show when={(d().unmatched.length || missing()) && library()?.kind === 'magnitide'}>
        <MenuItem onSelect={() => void chooseFromDevice(d())}>Add from {d().name}…</MenuItem>
      </Show>
      <Show when={d().kind === 'kobo' && library()?.kind === 'magnitide' && shelves().length}>
        <MenuItem
          title="Write your shelves as collections in Kobo's own app and KOReader (only books from this library; other collections stay)"
          onSelect={() => void syncDeviceShelves(d())}
        >
          Sync Shelves
        </MenuItem>
      </Show>
      <Show when={d().kind === 'kindle' && library()}>
        <MenuItem
          title="Put back the cover thumbnails a Kindle deletes once it's online, for books from this library (done on connecting too)"
          onSelect={() => void restoreKindleCovers(d())}
        >
          Restore Covers
        </MenuItem>
      </Show>
      <MenuItem onSelect={() => void rescanDevice(d())}>Rescan</MenuItem>
      <MenuItem onSelect={() => void reveal()}>Show in {fileManagerName}</MenuItem>
      <MenuItem onSelect={() => void ejectDevice(d())}>Eject “{d().name}”</MenuItem>
    </>
  );
}
