import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { resetBigPicture } from '../shell/bigPicture';
import { strings } from '../strings';
import type { LibSeries, LibVideo } from './library';
import { useNsfwItem } from './nsfwMenu';
import type { About } from './online';
import { PersonPage } from './PersonPage';
import { isNsfw, markNsfw, type PrivacyChoices } from './privacy';
import { PrivacySettings } from './PrivacySettings';

type Win = typeof window & { __TAURI_INTERNALS__?: { invoke: (cmd: string, args?: unknown) => Promise<unknown> } };

const p = strings.privacy;
const open: PrivacyChoices = { locked: false, hasPin: false, shown: false, hideNsfw: false, line: 'adult', labels: [{ name: 'Noir', hidden: false }, { name: 'Private', hidden: true }] };

/**
 * Pretends to be the desktop app: keeps the choices as `privacy.rs` does, and records the calls. With a PIN the
 * choices are shut until it is given, and nothing else is told.
 */
function desktop(start: PrivacyChoices = open, pin = '', more: (cmd: string, args: unknown) => unknown = () => undefined) {
  const calls: [string, unknown][] = [];
  let kept = start;
  let unlocked = !pin;
  const told = (): PrivacyChoices => (unlocked ? { ...kept, locked: false, hasPin: !!pin } : { locked: true, hasPin: true, shown: false, hideNsfw: false, line: 'adult', labels: [] });
  (window as Win).__TAURI_INTERNALS__ = {
    invoke: (cmd, args) => {
      calls.push([cmd, args]);
      const a = (args ?? {}) as Record<string, unknown>;
      switch (cmd) {
        case 'privacy_get':
          return Promise.resolve(told());
        case 'privacy_set':
          kept = { ...kept, shown: (a.shown as boolean | null) ?? kept.shown, hideNsfw: (a.hideNsfw as boolean | null) ?? kept.hideNsfw, line: (a.line as PrivacyChoices['line'] | null) ?? kept.line };
          return Promise.resolve(told());
        case 'privacy_label':
          kept = { ...kept, labels: kept.labels.map((l) => (l.name === a.name ? { ...l, hidden: a.hidden as boolean } : l)) };
          return Promise.resolve(told());
        case 'privacy_unlock':
          if (a.pin !== pin) return Promise.reject('wrong PIN');
          unlocked = true;
          return Promise.resolve(told());
        case 'privacy_pin':
          if (pin && a.current !== pin) return Promise.reject('wrong PIN');
          pin = (a.pin as string | null) ?? '';
          unlocked = true;
          return Promise.resolve(told());
        case 'privacy_lock':
          unlocked = !pin;
          kept = { ...kept, shown: false };
          return Promise.resolve(told());
        case 'organise_list':
          return Promise.resolve({ labels: [], collections: [], tags: [], members: [] });
        default: {
          const answer = more(cmd, args);
          return answer === undefined ? Promise.resolve(null) : Promise.resolve(answer);
        }
      }
    },
  };
  return calls;
}

const asked = (calls: [string, unknown][], cmd: string) => calls.filter((c) => c[0] === cmd).map((c) => c[1]);

afterEach(() => {
  delete (window as Win).__TAURI_INTERNALS__;
  resetBigPicture();
});

describe('Settings → Privacy', () => {
  it('shows the choices and keeps each one as it is changed', async () => {
    const calls = desktop();
    render(<PrivacySettings />);
    const shown = await screen.findByRole('switch', { name: new RegExp('^' + p.shown) });
    const nsfw = screen.getByRole('switch', { name: new RegExp('^' + p.hideNsfw) });
    expect([shown, nsfw].map((s) => (s as HTMLInputElement).checked)).toEqual([false, false]);

    await userEvent.click(nsfw);
    await waitFor(() => expect((screen.getByRole('switch', { name: new RegExp('^' + p.hideNsfw) }) as HTMLInputElement).checked).toBe(true));
    await userEvent.click(screen.getByRole('switch', { name: new RegExp('^' + p.shown) }));
    await waitFor(() => expect((screen.getByRole('switch', { name: new RegExp('^' + p.shown) }) as HTMLInputElement).checked).toBe(true));
    await userEvent.click(screen.getByRole('combobox', { name: new RegExp('^' + p.line) }));
    await userEvent.click(screen.getByRole('option', { name: p.lines.mature }));
    await waitFor(() => expect(asked(calls, 'privacy_set')).toHaveLength(3));
    // Only what was changed is sent: the rest stays as it is kept
    expect(asked(calls, 'privacy_set')).toEqual([
      { shown: null, hideNsfw: true, line: null },
      { shown: true, hideNsfw: null, line: null },
      { shown: null, hideNsfw: null, line: 'mature' },
    ]);
  });

  it('hides a label and shows it again', async () => {
    const calls = desktop();
    render(<PrivacySettings />);
    const noir = (await screen.findByRole('switch', { name: p.hideLabel('Noir') })) as HTMLInputElement;
    expect([noir.checked, (screen.getByRole('switch', { name: p.hideLabel('Private') }) as HTMLInputElement).checked]).toEqual([false, true]);
    await userEvent.click(noir);
    await waitFor(() => expect((screen.getByRole('switch', { name: p.hideLabel('Noir') }) as HTMLInputElement).checked).toBe(true));
    await userEvent.click(screen.getByRole('switch', { name: p.hideLabel('Private') }));
    await waitFor(() => expect(asked(calls, 'privacy_label')).toEqual([{ name: 'Noir', hidden: true }, { name: 'Private', hidden: false }]));
  });

  it('says so when there is no label yet', async () => {
    desktop({ ...open, labels: [] });
    render(<PrivacySettings />);
    expect(await screen.findByText(p.noLabels)).toBeTruthy();
  });

  it('shut with a PIN, names nothing until the PIN is given', async () => {
    desktop(open, '4711');
    render(<PrivacySettings />);
    const field = await screen.findByLabelText(p.pin);
    expect(screen.queryByText('Private')).toBeNull();
    expect(screen.queryByRole('switch')).toBeNull();

    await userEvent.type(field, '0000');
    await userEvent.click(screen.getByRole('button', { name: p.unlock }));
    expect(await screen.findByText(p.wrongPin)).toBeTruthy();
    expect(screen.queryByText('Private')).toBeNull();

    await userEvent.clear(screen.getByLabelText(p.pin));
    await userEvent.type(screen.getByLabelText(p.pin), '4711{Enter}');
    expect(await screen.findByRole('switch', { name: p.hideLabel('Private') })).toBeTruthy();
    // Shut again: what was shown for now is hidden with it, and a PIN typed on the page is not left in the field
    await userEvent.type(screen.getByLabelText(p.pinCurrent), '4711');
    await userEvent.click(screen.getByRole('button', { name: p.lock }));
    await waitFor(() => expect(screen.queryByRole('switch')).toBeNull());
    expect((screen.getByLabelText(p.pin) as HTMLInputElement).value).toBe('');
  });

  it('sets a PIN, and changes or removes it only with the one in use', async () => {
    const calls = desktop();
    render(<PrivacySettings />);
    const set = await screen.findByRole('button', { name: p.pinSet });
    expect((set as HTMLButtonElement).disabled).toBe(true);
    await userEvent.type(screen.getByLabelText(p.pinNew), '123');
    expect((set as HTMLButtonElement).disabled).toBe(true);
    await userEvent.type(screen.getByLabelText(p.pinNew), '4');
    await userEvent.click(set);
    const remove = await screen.findByRole('button', { name: p.pinRemove });
    expect(asked(calls, 'privacy_pin')).toEqual([{ current: null, pin: '1234' }]);

    await userEvent.type(screen.getByLabelText(p.pinCurrent), '9999');
    await userEvent.click(remove);
    expect(await screen.findByText(p.wrongPin)).toBeTruthy();
    await userEvent.clear(screen.getByLabelText(p.pinCurrent));
    await userEvent.type(screen.getByLabelText(p.pinCurrent), '1234');
    await userEvent.click(screen.getByRole('button', { name: p.pinRemove }));
    expect(await screen.findByRole('button', { name: p.pinSet })).toBeTruthy();
  });
});

describe('a title\'s NSFW line', () => {
  const film = (more: Partial<LibVideo> = {}): LibVideo => ({ id: 'v7', title: 'Crash', fileName: 'Crash.mkv', path: 'D:\\films\\Crash.mkv', ...more }) as LibVideo;

  function Line({ title, name }: { title: Parameters<ReturnType<typeof useNsfwItem>>[0]; name: string }) {
    const item = useNsfwItem()(title, name);
    return item && 'label' in item ? <span data-testid="line">{String(item.label)}</span> : null;
  }

  it('offers the other of the two', () => {
    desktop();
    const { rerender } = render(<Line title={{ video: film() }} name="Crash" />);
    expect(screen.getByTestId('line').textContent).toBe(p.markNsfw);
    rerender(<Line title={{ video: film({ nsfw: true }) }} name="Crash" />);
    expect(screen.getByTestId('line').textContent).toBe(p.unmarkNsfw);
    expect(isNsfw({ episode: film({ nsfw: true }) })).toBe(true);
  });

  it('names a film by its file, a series by its key and an episode by its own file', async () => {
    const calls = desktop();
    const series = { id: 's1', key: 'dark', title: 'Dark', episodes: [] } as unknown as LibSeries;
    await markNsfw([{ video: film() }, { series }, { episode: film({ id: 'v9' }) }], true);
    expect(asked(calls, 'nsfw_mark')).toEqual([{ items: [{ kind: 'film', key: 'v7' }, { kind: 'series', key: 'dark' }, { kind: 'episode', key: 'v9' }], nsfw: true }]);
  });

  it('is not there outside the desktop app', () => {
    render(<Line title={{ video: film() }} name="Crash" />);
    expect(screen.queryByTestId('line')).toBeNull();
  });
});

describe('a title someone is known for that is not in the library', () => {
  const about: About = {
    name: 'Carol Reed',
    biography: null,
    born: null,
    died: null,
    birthplace: null,
    department: 'Directing',
    photo: null,
    known: [
      { kind: 'movie', id: 1092, title: 'The Third Man', year: 1949, part: 'Director', posterPath: null, owned: null },
      { kind: 'tv', id: 5, title: 'A series', year: 1960, part: 'Director', posterPath: null, owned: null },
    ],
  } as About;
  const page = () =>
    render(<PersonPage person={{ id: 2, name: 'Carol Reed' }} films={[]} series={[]} history={new Map()} onOpenFilm={vi.fn()} onOpenSeries={vi.fn()} onBack={vi.fn()} backLabel="Back" />);
  const answers = (cmd: string) => (cmd === 'person_about' ? about : cmd === 'person_get' ? { id: 2, name: 'Carol Reed', face: null, parts: [], films: [], series: [] } : undefined);

  it('opens its page on the web, by the tile and by the button over its picture', async () => {
    const calls = desktop(open, '', answers);
    page();
    const tile = await screen.findByRole('button', { name: /^The Third Man/ });
    expect(tile.getAttribute('aria-disabled')).toBeNull();
    await userEvent.click(tile);
    await userEvent.click(screen.getByRole('button', { name: p.seeOnImdbFor('A series') }));
    await waitFor(() => expect(asked(calls, 'known_page_open')).toEqual([{ kind: 'movie', id: 1092 }, { kind: 'tv', id: 5 }]));
  });

  it('only says what it is outside the desktop app', async () => {
    vi.spyOn(await import('./online'), 'personAbout').mockResolvedValue(about);
    page();
    const tile = await screen.findByRole('button', { name: /^The Third Man/ });
    expect(tile.getAttribute('aria-disabled')).toBe('true');
    expect(screen.queryByRole('button', { name: p.seeOnImdbFor('The Third Man') })).toBeNull();
    vi.restoreAllMocks();
  });
});
