import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { NotifyContext } from '../shell/notify';
import { strings } from '../strings';
import { albumGroups, artistDetails, personFacts, type ArtistInfo, type ArtistLooks, type Person } from './artistLookup';
import { LookDialog } from './LookDialog';
import { EMPTY_LIBRARY, type LibAlbum, type LibTrack, type Library } from './library';
import type { AlbumEntry } from './music';
import { MusicPage } from './MusicPage';
import { resetOnline } from './online';
import { PlaybackProvider } from './playback';

const w = strings.artist;
const JONI: Person = { id: 'p1', name: 'Joni Mitchell', about: 'Canadian singer-songwriter', kind: 'Person', country: 'CA', area: 'Canada', begin: '1943-11-07', end: null, ended: false };
const OTHER: Person = { ...JONI, id: 'p2', about: null, kind: null, country: null, area: null, begin: null };
const UNKNOWN: ArtistInfo = { state: null, look: false, reasons: [], person: null, genres: [], genresOnline: false, joint: false, kinds: {}, on: true };
const KNOWN: ArtistInfo = { ...UNKNOWN, state: 'matched', person: JONI, genres: ['folk', 'jazz', 'pop', 'rock'], genresOnline: true };

let info: ArtistInfo = UNKNOWN;
let names: Record<string, string[]> = {};
let looks: ArtistLooks = { unsure: [], alike: [] };
let refused = false;
const invoke = vi.fn(async (cmd?: string): Promise<unknown> => {
  switch (cmd) {
    case 'engine_status':
      return { idle: 'yes' };
    case 'music_artist':
      return info;
    case 'music_artist_names':
      return names;
    case 'music_artist_search':
      return [JONI, OTHER];
    case 'music_artist_set_match':
      if (refused) throw 'no answer';
      return null;
    case 'music_artist_look_ok':
      looks = { ...looks, unsure: [] };
      return null;
    case 'music_artist_join':
    case 'music_artist_two':
      looks = { ...looks, alike: [] };
      return cmd === 'music_artist_join' ? { keys: ['x'], rows: [] } : null;
    case 'music_artist_look_list':
      return looks;
    default:
      return cmd?.endsWith('_list') ? [] : null;
  }
});
const asked = (cmd: string) => (invoke.mock.calls as unknown[][]).filter((c) => c[0] === cmd).map((c) => c[1]);

type Internals = { __TAURI_INTERNALS__?: unknown };
beforeAll(() => {
  (window as Internals).__TAURI_INTERNALS__ = { invoke, transformCallback: () => 1, unregisterCallback: () => {}, metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } } };
});
afterAll(() => {
  delete (window as Internals).__TAURI_INTERNALS__;
});
beforeEach(() => {
  invoke.mockClear();
  info = UNKNOWN;
  names = {};
  looks = { unsure: [], alike: [] };
  refused = false;
  resetOnline();
});

const song = (id: string, artist: string, album: string): LibTrack => ({ id, title: `Song ${id}`, artist, album, number: 1, disc: null, year: null, duration: 200, path: `D:/Music/${id}.flac`, unplayable: false });
const of = (id: string, title: string, artist: string, year: number | null = null): LibAlbum => ({ id, key: id, title, artist, year, trackIds: [`t${id}`] });
const JONIS = [of('a1', 'Blue', 'Joni Mitchell', 1971), of('a2', 'Shadows', 'Joni Mitchell', 1980), of('a3', 'Spare', 'Joni Mitchell', 1990)];
const LIBRARY: Library = { ...EMPTY_LIBRARY, roots: ['D:/Music'], tracks: [...JONIS.map((a) => song(`t${a.id}`, a.artist, a.title)), song('tb', 'Joni & Ella', 'Duets')], albums: [...JONIS, { ...of('b', 'Duets', 'Joni & Ella'), trackIds: ['tb'] }] };

const notify = vi.fn();
async function artists() {
  const user = userEvent.setup();
  render(
    <NotifyContext.Provider value={notify}>
      <PlaybackProvider>
        <MusicPage library={LIBRARY} />
      </PlaybackProvider>
    </NotifyContext.Provider>,
  );
  await user.click(screen.getAllByText(strings.music.views.artists)[0]);
  return user;
}
async function open(name = 'Joni Mitchell') {
  const user = await artists();
  await user.click(screen.getByText(name));
  await waitFor(() => expect(asked('music_artist')).toContainEqual({ name }));
  return user;
}
const facts = () => document.querySelector('.ps-title-header-facts')?.textContent ?? '';
const headings = () => screen.getAllByRole('heading', { level: 3 }).map((h) => h.textContent);

describe('An artist in words', () => {
  it('says what they are, where they are from and when', () => {
    expect(personFacts(JONI)).toEqual(['Solo artist', 'Canada', 'Born 1943']);
    expect(personFacts({ ...JONI, end: '2007-01-02', ended: true })).toEqual(['Solo artist', 'Canada', '1943–2007']);
    const band = { ...JONI, kind: 'Group', country: 'XE', area: 'Mariupol', begin: '1994' };
    expect(personFacts(band)).toEqual(['Group', 'Mariupol', 'Since 1994']);
    expect(personFacts({ ...band, ended: true })).toContain('Formed 1994');
    expect(personFacts({ ...band, end: '2005', ended: true })).toContain('1994–2005');
    expect(personFacts(OTHER)).toEqual([]);
  });

  it('says nothing of someone who is not sure, but the genres of the files', () => {
    expect(artistDetails(KNOWN)).toEqual(['Solo artist', 'Canada', 'Born 1943', 'folk, jazz, pop']);
    expect(artistDetails({ ...KNOWN, look: true, genres: ['folk'] })).toEqual(['folk']);
    expect(artistDetails(null)).toEqual([]);
  });

  it('puts an album under one heading by its kind', () => {
    const entry = (id: string, various = false) => ({ id, various }) as AlbumEntry;
    const kinds = {
      live: { primary: 'Album', secondary: ['Live'] },
      ep: { primary: 'EP', secondary: ['Live'] },
      best: { primary: 'Album', secondary: ['Compilation', 'Live'] },
      single: { primary: 'Single', secondary: [] },
      other: { primary: 'Broadcast', secondary: [] },
    };
    const groups = albumGroups([entry('best'), entry('live'), entry('unknown'), entry('ep'), entry('many', true), entry('single'), entry('other')], kinds);
    expect(groups.map(([g, list]) => [g, list.map((a) => a.id)])).toEqual([['albums', ['unknown', 'other']], ['eps', ['ep']], ['singles', ['single']], ['live', ['live']], ['compilations', ['best', 'many']]]);
  });
});

describe("An artist's page", () => {
  it('has their facts, their page online, and their albums by kind', async () => {
    info = { ...KNOWN, kinds: { a2: { primary: 'Album', secondary: ['Live'] }, a3: { primary: 'EP', secondary: [] } } };
    const user = await open();
    await waitFor(() => expect(facts()).toContain('Solo artist · Canada · Born 1943 · folk, jazz, pop · '));
    expect(headings()).toEqual([w.groups.albums, w.groups.eps, w.groups.live]);
    expect(within(screen.getByRole('region', { name: w.groups.live })).getByText('Shadows')).toBeTruthy();
    await user.click(screen.getByRole('button', { name: w.page }));
    await waitFor(() => expect(asked('music_artist_open')).toEqual([{ name: 'Joni Mitchell' }]));
    expect(screen.getByRole('button', { name: w.link })).toBeTruthy();
  });

  it('is as before while nothing is known, but for the way to find them', async () => {
    const user = await open();
    const find = await screen.findByRole('button', { name: w.linkFind });
    expect(headings()).toEqual([strings.music.albums]);
    await user.click(find);
    expect(screen.queryByRole('button', { name: w.page })).toBeNull();
    // Their name is searched for at once; a refusal is said in the dialog, which stays
    const dialog = within(screen.getByRole('dialog'));
    expect(asked('music_artist_search')).toEqual([{ name: 'Joni Mitchell' }]);
    refused = true;
    await user.click((await dialog.findAllByRole('button', { name: /Joni Mitchell/ }))[0]);
    expect(await dialog.findByRole('alert')).toBeTruthy();
    refused = false;
    await user.click(dialog.getByText('Canadian singer-songwriter · Solo artist · Canada · Born 1943'));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(asked('music_artist_set_match').at(-1)).toEqual({ name: 'Joni Mitchell', external: 'p1' });
  });

  it('asks when it is not sure who this is, and shows no fact until it is', async () => {
    info = { ...KNOWN, look: true, reasons: ['several', 'unheard-of'], genres: [] };
    const user = await open();
    expect(await screen.findByText(w.unsure('Joni Mitchell', 'Canadian singer-songwriter · Solo artist · Canada · Born 1943', w.reasons.several))).toBeTruthy();
    expect(facts()).not.toContain('Canada');
    expect(screen.queryByRole('button', { name: w.page })).toBeNull();
    await user.click(screen.getByRole('button', { name: strings.look.right }));
    expect(asked('music_artist_look_ok')).toEqual([{ name: 'Joni Mitchell' }]);
    await waitFor(() => expect(screen.queryByRole('button', { name: strings.look.right })).toBeNull());
  });

  it('offers nobody to look for on a page of several artists', async () => {
    info = { ...UNKNOWN, joint: true };
    await open('Joni & Ella');
    await screen.findByRole('button', { name: strings.edit.details });
    expect(screen.queryByRole('button', { name: w.linkFind })).toBeNull();
  });

  it('is found by another name, which the suggestion says', async () => {
    names = { 'Joni Mitchell': ['Joni Mitchell', 'Roberta Joan Anderson'] };
    const user = await artists();
    await waitFor(() => expect(asked('music_artist_names').length).toBeGreaterThan(0));
    await user.type(screen.getByRole('combobox', { name: strings.music.search }), 'roberta');
    const option = await screen.findByRole('option', { name: /Joni Mitchell/ });
    expect(option.textContent).toContain(w.alsoNamed('Roberta Joan Anderson'));
  });
});

describe('Artists that need a look', () => {
  const side = (name: string, albums: number, songs: number) => ({ name, albums, songs });
  const show = () => {
    render(
      <NotifyContext.Provider value={notify}>
        <LookDialog open kind="artists" onClose={() => {}} />
      </NotifyContext.Provider>,
    );
    return userEvent.setup();
  };
  beforeEach(() => {
    notify.mockClear();
    looks = { unsure: [{ here: side('Joni', 1, 9), person: JONI, reasons: ['other-name'] }], alike: [{ from: side('Joni Mitchel', 1, 4), to: side('Joni Mitchell', 3, 30) }] };
  });

  it('says who is not sure, and that two names may be one: joining them can be undone', async () => {
    const user = show();
    const unsure = within(await screen.findByRole('list', { name: w.look.unsure }));
    expect(unsure.getByText(w.reasons['other-name'])).toBeTruthy();
    await user.click(unsure.getByRole('button', { name: strings.look.right }));
    await waitFor(() => expect(screen.queryByRole('list', { name: w.look.unsure })).toBeNull());
    expect(screen.getByText(w.look.pair('Joni Mitchel', 'Joni Mitchell'))).toBeTruthy();
    await user.click(screen.getByRole('button', { name: w.look.join }));
    expect(await screen.findByText(strings.look.done)).toBeTruthy();
    expect(asked('music_artist_join')).toEqual([{ from: 'Joni Mitchel', to: 'Joni Mitchell' }]);
    const [said, , more] = notify.mock.calls[0] as [string, string, { action: { onClick: () => void } }];
    expect(said).toBe(w.look.joined('Joni Mitchel', 'Joni Mitchell'));
    more.action.onClick();
    await waitFor(() => expect(asked('music_artist_part')).toEqual([{ joined: { keys: ['x'], rows: [] } }]));
  });

  it('remembers that they are two', async () => {
    const user = show();
    await user.click(await screen.findByRole('button', { name: w.look.two }));
    await waitFor(() => expect(asked('music_artist_two')).toEqual([{ a: 'Joni Mitchel', b: 'Joni Mitchell' }]));
    await waitFor(() => expect(screen.queryByRole('list', { name: w.look.same })).toBeNull());
  });
});
