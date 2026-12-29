import { createResource, createSignal, For, Show } from 'solid-js';
import TriangleAlert from 'lucide-solid/icons/triangle-alert';

import { api, errorMessage, type BackgroundStatus, type Reader, type ServerStatus } from '../../api';
import { confirm } from '../../confirm';
import { LOCAL_READER, readers, refreshReadingLog } from '../../readingLog';
import { toast } from '../../toast';
import { button, Callout, Group, Heading, help, Row, Toggle } from './parts';

const mac = /Mac/.test(navigator.userAgent);
/** Where the icon that's left when the window closes goes. */
const tray = mac ? 'menu bar' : 'system tray';

/** Serving with the window closed, and starting at login. */
function BackgroundSettings() {
  const [status, { mutate }] = createResource(() => api.backgroundStatus().catch(() => undefined));
  const [busy, setBusy] = createSignal(false);

  const change = async (set: () => Promise<BackgroundStatus>) => {
    setBusy(true);
    try {
      mutate(await set());
    } catch (err) {
      toast(errorMessage(err), { error: true });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Show when={status()}>
      {(b) => (
        <Group title="With the window closed">
          <Row
            label="Keep serving when the window is closed"
            description={
              <Show
                when={b().noTray}
                fallback={`While the library is shared, closing the window leaves it shared, with an icon in the ${tray} to open Magnitide again or quit it.`}
              >
                {(why) => <span class="text-danger">{why()}</span>}
              </Show>
            }
          >
            <Toggle
              label="Keep serving when the window is closed"
              checked={b().keepServing && !b().noTray}
              disabled={busy() || !!b().noTray}
              onChange={(on) => void change(() => api.setKeepServing(on))}
            />
          </Row>
          <Row
            label="Start at login"
            description={
              b().keepServing && !b().noTray
                ? `Magnitide starts when you log in. While the library is shared, it starts in the ${tray}, without a window.`
                : 'Magnitide starts when you log in.'
            }
          >
            <Toggle
              label="Start at login"
              checked={b().startAtLogin}
              disabled={busy()}
              onChange={(on) => void change(() => api.setStartAtLogin(on))}
            />
          </Row>
        </Group>
      )}
    </Show>
  );
}

/**
 * Whose reading is kept apart from yours: the user names other people sign
 * in to the server with. Any other name is you (see reading_log.rs).
 */
function ReadersSettings() {
  const [name, setName] = createSignal('');
  const [busy, setBusy] = createSignal(false);
  const others = () => readers().filter((r) => r.id !== LOCAL_READER);

  const change = async (make: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await make();
      await refreshReadingLog();
    } catch (err) {
      toast(errorMessage(err), { error: true });
    } finally {
      setBusy(false);
    }
  };

  const add = () => {
    const wanted = name().trim();
    if (!wanted || busy()) return;
    void change(async () => {
      await api.addReader(wanted);
      setName('');
    });
  };

  const remove = async (reader: Reader) => {
    const ok = await confirm({
      title: `Remove ${reader.name}?`,
      message: () => (
        <p>
          Magnitide forgets {reader.name}’s reading log. Anything signed in as {reader.name} afterwards counts as yours
          again, as it did before.
        </p>
      ),
      confirm: 'Remove Reader',
      danger: true,
    });
    if (ok) void change(() => api.removeReader(reader.id));
  };

  return (
    <Group
      title="Readers"
      description={
        <>
          <p>
            Whoever signs in is taken to be you, whatever user name they use: their positions move how far you are in a
            book, and their reading statistics join your reading log.
          </p>
          <p>
            Add the user name someone else signs in with on their e-reader, and from then on their reading is kept apart
            from yours, with a log of its own to turn to on the Reading page.
          </p>
        </>
      }
    >
      <For each={others()}>
        {(reader) => (
          <Row label={reader.name}>
            <button class={button} disabled={busy()} onClick={() => void remove(reader)}>
              Remove
            </button>
          </Row>
        )}
      </For>
      <Row
        label="Add a reader"
        description="The user name they use for KOReader’s progress sync and for its cloud storage."
      >
        <input
          type="text"
          autocomplete="off"
          autocapitalize="off"
          spellcheck={false}
          aria-label="The reader’s user name"
          placeholder="User name"
          class="h-7 w-44 rounded-control border border-line bg-field px-2 text-xs outline-none focus:border-focus"
          value={name()}
          onInput={(e) => setName(e.currentTarget.value)}
          onKeyDown={(e) => e.key === 'Enter' && add()}
        />
        <button class={button} disabled={!name().trim() || busy()} onClick={add}>
          Add
        </button>
      </Row>
    </Group>
  );
}

export function ServerSettings() {
  const [status, { mutate }] = createResource(() => api.serverStatus().catch(() => undefined));
  const [port, setPort] = createSignal('');
  const [password, setPassword] = createSignal('');
  const [busy, setBusy] = createSignal(false);

  const update = async (enabled: boolean, newPassword: string | null = null) => {
    const current = status();
    if (!current) return;
    const n = Number(port() || current.port);
    if (!Number.isInteger(n) || n < 1024 || n > 65535) {
      toast('Pick a port from 1024 to 65535.', { error: true });
      return;
    }
    setBusy(true);
    try {
      const next: ServerStatus = await api.setServer(enabled, n, newPassword);
      mutate(next);
      setPort('');
      if (newPassword !== null) {
        setPassword('');
        toast(newPassword ? 'Password saved' : 'Password removed');
      }
    } catch (err) {
      toast(errorMessage(err), { error: true });
    } finally {
      setBusy(false);
    }
  };

  const copy = (text: string, what: 'Address' | 'Command' = 'Address') =>
    navigator.clipboard.writeText(text).then(
      () => toast(`${what} copied`),
      () => toast(`Couldn't copy the ${what.toLowerCase()}`, { error: true }),
    );

  return (
    <>
      <Heading title="Library Server">
        <p>
          Shares the open library on your Wi-Fi while Magnitide is running, and if you like, with its window closed.
        </p>
        <p>
          E-reader web browsers (Kobo’s, Kindle’s, a phone’s) get a simple page to download books from. Reading apps
          such as KOReader can add it as an OPDS catalogue, and sync reading positions through it.
        </p>
        <p>It’s read-only: nothing on it can change your library.</p>
      </Heading>
      <Show when={status()}>
        {(s) => (
          <>
            <Group>
              <Row
                label="Share the library"
                description={
                  <Show when={s().error} fallback="Off until you turn it on; remembered after that.">
                    <span class="text-danger">{s().error}</span>
                  </Show>
                }
              >
                <Toggle
                  label="Share the library on the network"
                  checked={s().enabled}
                  disabled={busy()}
                  onChange={(on) => void update(on)}
                />
              </Row>
              <Row label="Port" description="Change it if another app already uses this one.">
                <input
                  type="number"
                  min="1024"
                  max="65535"
                  aria-label="Port"
                  class="h-7 w-24 rounded-control border border-line bg-field px-2 text-xs tabular-nums outline-none focus:border-focus"
                  value={port() || String(s().port)}
                  onInput={(e) => setPort(e.currentTarget.value)}
                  onKeyDown={(e) => e.key === 'Enter' && port() && void update(s().enabled)}
                  onBlur={() => port() && Number(port()) !== s().port && void update(s().enabled)}
                />
              </Row>
              <Row
                label="Password"
                description={
                  <>
                    {s().hasPassword
                      ? 'Browsers and apps ask for it (any user name works). '
                      : 'Without one, anyone on your network can browse and download your books. '}
                    Kept in {s().passwordStorage.place}.
                    <Show when={s().passwordStorage.fallback}>
                      <span class="mt-1 block text-danger">
                        {s().passwordStorage.fallback} It stays in the settings file, readable only by you, until a
                        keychain is running when Magnitide starts.
                      </span>
                    </Show>
                  </>
                }
              >
                <input
                  type="password"
                  autocomplete="new-password"
                  aria-label="Server password"
                  placeholder={s().hasPassword ? 'Saved · type to replace' : 'None'}
                  class="h-7 w-44 rounded-control border border-line bg-field px-2 text-xs outline-none focus:border-focus"
                  value={password()}
                  onInput={(e) => setPassword(e.currentTarget.value)}
                  onKeyDown={(e) => e.key === 'Enter' && password() && void update(s().enabled, password())}
                />
                <button
                  class={button}
                  disabled={!password() || busy()}
                  onClick={() => void update(s().enabled, password())}
                >
                  Save
                </button>
                <Show when={s().hasPassword}>
                  <button class={button} disabled={busy()} onClick={() => void update(s().enabled, '')}>
                    Remove
                  </button>
                </Show>
              </Row>
            </Group>
            <ReadersSettings />
            <BackgroundSettings />
            <Show when={s().running && s().url}>
              {(url) => (
                <Group title="Connecting">
                  <div class="flex gap-5 py-4">
                    <Show when={s().qrSvg}>
                      {(svg) => (
                        <div
                          class="size-36 flex-none overflow-hidden rounded-inset bg-white p-1.5 [&>svg]:size-full"
                          role="img"
                          aria-label={`QR code for ${url()}`}
                          // Our own SVG, made by the qrcode crate from the address.
                          innerHTML={svg()}
                        />
                      )}
                    </Show>
                    <div class="min-w-0 flex-1 space-y-3">
                      <div>
                        <div class="flex items-center gap-2">
                          <span class="font-mono text-sm font-medium break-all select-all">{url()}</span>
                          <button class={button} onClick={() => void copy(url())}>
                            Copy
                          </button>
                        </div>
                        <Show when={s().otherUrls.length > 0}>
                          <p class={`mt-1 ${help}`}>
                            On another network: <span class="font-mono select-all">{s().otherUrls.join(', ')}</span>
                          </p>
                        </Show>
                      </div>
                      <dl class="space-y-2">
                        <div>
                          <dt class="font-medium">Kobo</dt>
                          <dd class={help}>
                            More › Beta Features › Web Browser, then go to this address. Books download straight into
                            your library, as KEPUB.
                          </dd>
                        </div>
                        <div>
                          <dt class="font-medium">KOReader and other reading apps</dt>
                          <dd class={help}>
                            Add an OPDS catalogue at <span class="font-mono break-all select-all">{url()}opds</span>.
                          </dd>
                        </div>
                        <div>
                          <dt class="font-medium">KOReader progress sync</dt>
                          <dd class={help}>
                            In a book, Tools › Progress sync › Custom sync server:{' '}
                            <span class="font-mono break-all select-all">{url().replace(/\/$/, '')}</span>. Then Log in
                            with any user name and{' '}
                            {s().hasPassword ? 'the password above' : 'any password (set one above to keep others out)'}
                            . Positions are kept by user name, and they’re yours unless the name is one of the readers
                            above. A position in a book sent to a device or downloaded from here shows in the library as
                            how far you are.
                          </dd>
                        </div>
                        <div>
                          <dt class="font-medium">KOReader reading statistics</dt>
                          <dd class={help}>
                            Tools › Cloud storage, add a WebDAV server at{' '}
                            <span class="font-mono break-all select-all">{url()}dav</span> with any user name and{' '}
                            {s().hasPassword ? 'the password above' : 'any password'}. Then Tools › Reading statistics ›
                            Settings › Cloud sync, choose it and its folder, and Sync now. What KOReader recorded shows
                            on the Reading page, each time it syncs.
                          </dd>
                        </div>
                      </dl>
                    </div>
                  </div>
                </Group>
              )}
            </Show>
            <Show when={s().running && (mac || s().vpn || s().firewall)}>
              <Callout icon={TriangleAlert} title="If devices can’t connect" tone="warning">
                <Show when={mac}>
                  <p>If macOS asks whether Magnitide may accept incoming connections, allow it.</p>
                </Show>
                <Show when={s().vpn}>
                  <p>
                    A VPN is on: allow local network (LAN) connections in its settings, or turn it off while you
                    download.
                  </p>
                </Show>
                <Show when={s().firewall}>
                  {(f) => (
                    <>
                      <p>
                        This computer’s firewall ({f().name}) is on and doesn’t seem to let devices reach port{' '}
                        {s().port}, so they time out. Allow it in a terminal:
                      </p>
                      <div class="flex items-center gap-2">
                        <code class="min-w-0 flex-1 rounded-inset bg-bg/60 px-2 py-1 font-mono text-[11.5px] break-all text-fg select-all">
                          {f().command}
                        </code>
                        <button class={button} onClick={() => void copy(f().command, 'Command')}>
                          Copy
                        </button>
                      </div>
                    </>
                  )}
                </Show>
              </Callout>
            </Show>
          </>
        )}
      </Show>
    </>
  );
}
