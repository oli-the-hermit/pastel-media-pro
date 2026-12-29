import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { defaultLabels } from '@pastel-studio/react';
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { NotifyContext } from '../shell/notify';
import { strings } from '../strings';
import { EMPTY_LIBRARY, libraryChanged, type LibAlbum, type LibTrack, type Library } from './library';
import { MusicPage } from './MusicPage';
import type { CoverChoices } from './albumCovers';
import { editionLine, firstOf, kindOf, searchOf, type AlbumCandidate, type AlbumInfo, type AlbumLook, type AlikeAlbums, type Compared, type Edition } from './musicLookup';
import { resetOnline, type MusicStatus, type OnlineStatus } from './online';
import { OnlineSettings } from './OnlineSettings';
import { PlaybackProvider } from './playback';

const KEY = 'joni mitchell|blue';
const a = strings.album;

const NOTHING: AlbumInfo = {
  state: null, look: false, reasons: [], found: null, foundArtist: null, group: null, primary: null, secondary: [], first: null, label: null, catalog: null,
  genres: [], genresOnline: false, edition: null, editionOwn: false, editionSongs: null, songs: 3, on: false,
};
const FOUND: AlbumInfo = {
  ...NOTHING, state: 'matched', look: true, reasons: ['close-name', 'tag-id'], found: 'Blue', foundArtist: 'Joni Mitchell', group: 'g1', primary: 'Album', secondary: ['Live'],
  first: '1971-06-22', label: 'Reprise', catalog: 'MS 2038', genres: ['folk', 'pop'], genresOnline: true, edition: 'e1', editionSongs: 12, on: true,
};
const EDITIONS: Edition[] = [
  { id: 'e1', title: 'Blue', date: '1971-06-22', country: 'US', status: 'Official', labels: [{ name: 'Reprise', catalog: 'MS 2038' }], format: 'Vinyl', discs: [10] },
  { id: 'e2', title: 'Blue', date: '1999', country: 'XE', status: 'Official', labels: [], format: 'CD', discs: [10, 2] },
];
const CANDIDATES: AlbumCandidate[] = [
  { id: 'g2', title: 'Blue', artist: 'Joni Mitchell', primary: 'Album', secondary: [], year: 1971 },
  { id: 'g3', title: 'Blue', artist: 'Third Eye Blind', primary: 'Album', secondary: [], year: 1999 },
];
const LOOK: AlbumLook = { key: KEY, albumId: 'a0', name: 'Blue', artist: 'Joni Mitchell', found: 'Blue', foundArtist: 'Joni Mitchell', year: 1971, reasons: ['several'] };
const COMPARED: Compared = {
  mine: { title: 'Blue', artist: 'Joni Mitchell', year: null, songs: 2 },
  found: { title: 'Blue', artist: 'Joni Mitchell', year: 1971, songs: 2 },
  rows: [
    { disc: 1, mine: { number: 1, title: 'All I Want', secs: 214 }, theirs: { number: 1, title: 'All I Want', secs: 212 }, differs: [] },
    { disc: 1, mine: { number: 2, title: 'Track 02', secs: 208 }, theirs: { number: 2, title: 'My Old Man', secs: 208 }, differs: ['title'] },
  ],
  reasons: ['several'],
};
const COVERS: CoverChoices = { current: 'folder', automatic: 'folder', own: false, source: null, here: [{ id: 'f1', name: 'back.jpg' }, { id: 'f2', name: null }, { id: 'f3', name: 'broken.png' }], online: true };
const MUSIC_OFF: MusicStatus = { on: false, places: [], matched: 0, unmatched: 0, look: 0, waiting: 0, trouble: null };
const MUSIC_ON: MusicStatus = { on: true, places: [{ id: 1, path: 'D:\\Music', enabled: true }], matched: 3, unmatched: 1, look: 1, waiting: 2, trouble: null };

/** What the stand-in for the desktop app answers with: each test sets what it needs. */
let info: AlbumInfo = NOTHING;
let music: MusicStatus = MUSIC_OFF;
let looks: AlbumLook[] = [];
let alike: AlikeAlbums[] = [];
const status = (): OnlineStatus => ({ tmdbKey: false, omdbKey: false, language: 'en-US', places: [], matched: 0, unmatched: 0, look: 0, waiting: 0, trouble: null, albumCovers: false, music });

let covers: CoverChoices = COVERS;
/** The next edition to save is refused. */
let refused = false;
const invoke = vi.fn(async (cmd?: string, args?: Record<string, unknown>): Promise<unknown> => {
  switch (cmd) {
    case 'engine_status':
      return { idle: 'yes' };
    case 'online_status':
    case 'music_lookup_now':
      return status();
    case 'music_set':
      music = args?.on ? MUSIC_ON : MUSIC_OFF;
      return status();
    case 'music_set_place':
      music = { ...music, places: music.places.map((p) => (p.id === args?.placeId ? { ...p, enabled: args.enabled as boolean } : p)) };
      return status();
    case 'music_album':
      return info;
    case 'music_search':
      return CANDIDATES;
    case 'music_editions':
      return EDITIONS;
    case 'music_set_edition':
      if (refused) throw 'no answer';
      return null;
    case 'music_compare':
      return COMPARED;
    case 'album_covers_get':
      return covers;
    case 'album_cover_here':
      return args?.id === 'f3' ? null : { hash: `made-${String(args?.id)}`, width: 1000, height: 1000, at: null, tone: null };
    case 'album_cover_online':
      return { hash: 'made-online', width: 500, height: 500, at: null, tone: null };
    case 'music_look_list':
      return looks;
    case 'music_album_alike':
      return alike;
    case 'music_album_join':
    case 'music_album_two':
      if (refused) throw 'no answer';
      alike = alike.filter((p) => p.from.key !== args?.a);
      return null;
    case 'music_look_ok':
      looks = looks.filter((l) => l.key !== args?.key);
      return null;
    default:
      return cmd?.endsWith('_list') ? [] : null;
  }
});
const asked = (cmd: string) => invoke.mock.calls.filter((c) => c[0] === cmd).map((c) => c[1]);

type Internals = { __TAURI_INTERNALS__?: unknown };
beforeAll(() => {
  (window as Internals).__TAURI_INTERNALS__ = { invoke, transformCallback: () => 1, unregisterCallback: () => {}, metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } } };
});
afterAll(() => {
  delete (window as Internals).__TAURI_INTERNALS__;
});
beforeEach(() => {
  invoke.mockClear();
  refused = false;
  info = NOTHING;
  music = MUSIC_OFF;
  looks = [];
  alike = [];
  covers = COVERS;
  resetOnline();
});

const song = (n: number): LibTrack => ({ id: `t${n}`, title: `Song ${n}`, artist: 'Joni Mitchell', album: 'Blue', number: n, disc: null, year: null, duration: 200, path: `D:/Music/Blue/0${n}.flac`, unplayable: false });
const SONGS = [song(1), song(2), song(3)];
const BLUE: LibAlbum = { id: 'a0', key: KEY, title: 'Blue', artist: 'Joni Mitchell', year: null, trackIds: SONGS.map((t) => t.id) };
const LIBRARY: Library = { ...EMPTY_LIBRARY, roots: ['D:/Music'], tracks: SONGS, albums: [BLUE] };

/** The album's page, once what is known of it was read. */
async function open(library: Library = LIBRARY) {
  const user = userEvent.setup();
  render(
    <PlaybackProvider>
      <MusicPage library={library} />
    </PlaybackProvider>,
  );
  await user.click(screen.getByText('Blue'));
  await waitFor(() => expect(asked('music_album')).toEqual([{ key: KEY }]));
  return user;
}
const kind = () => document.querySelector('.ps-album-header-kind')?.textContent;
const menu = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(within(document.querySelector<HTMLElement>('.ps-album-header')!).getByRole('button', { name: defaultLabels.moreActions }));
  return screen.getAllByRole('menuitem').map((i) => i.textContent);
};

/** The dock at the header's corner: what can be done about the album itself. */
const dock = () => within(screen.getByRole('group', { name: a.tools }));
const gear = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(dock().getByRole('button', { name: strings.edit.menu }));
  return screen.getAllByRole('menuitem').map((i) => i.textContent);
};

describe('An album’s page, with what was found of it online', () => {
  it('is as it was while nothing was looked up', async () => {
    const user = await open();
    expect(kind()).toBe(defaultLabels.album);
    expect(screen.queryByRole('note')).toBeNull();
    expect(screen.queryByText(a.firstReleased)).toBeNull();
    expect(document.querySelector('.mp-album-more')).toBeNull();
    // Beside Play, what acts on its songs; at the corner, what is about the album: it can be found right there
    const items = await menu(user);
    expect(items.some((i) => i === a.edition || i === strings.edit.details)).toBe(false);
    await user.keyboard('{Escape}');
    expect(dock().getByRole('button', { name: a.linkFind })).toBeTruthy();
    expect(await gear(user)).toEqual([strings.edit.details, a.cover.menu]);
  });

  it('says its kind, when it first came out, its label, its genres and how much of it is here', async () => {
    info = FOUND;
    await open();
    await waitFor(() => expect(kind()).toBe(a.kinds.Live));
    const released = screen.getByText(a.firstReleased).parentElement!.textContent!;
    expect(released).toContain('1971');
    expect(released).toContain('22');
    expect(screen.getByText('Reprise · MS 2038')).toBeTruthy();
    expect([...document.querySelectorAll('.mp-album-more > span')].map((s) => s.textContent)).toEqual(['folk, pop', a.part(3, 12)]);
  });

  it('reads it again when the library says something changed', async () => {
    await open();
    expect(kind()).toBe(defaultLabels.album);
    // A lookup ended, or another edition was saved: the library is the same, what is known of the album is not
    info = FOUND;
    act(() => libraryChanged());
    await waitFor(() => expect(kind()).toBe(a.kinds.Live));
    expect(asked('music_album')).toHaveLength(2);
  });

  it('says a month or a year in words, and not the year the page already shows', async () => {
    info = { ...FOUND, look: false, first: '1971-06', genres: [], editionSongs: 3 };
    await open();
    const june = firstOf('1971-06')!.words!;
    await waitFor(() => expect(screen.getByText(a.firstReleasedIn(june))).toBeTruthy());
    // A whole day has its own line on the card; a month or a year has none there
    expect(screen.queryByText(a.firstReleased)).toBeNull();
    expect(firstOf('1971')).toEqual({ words: '1971', year: 1971 });
    expect(firstOf('1971-06-22')).toEqual({ date: '1971-06-22T12:00:00', year: 1971 });
    expect(firstOf('soon')).toBeNull();
  });

  it('names the kinds MusicBrainz knows with the four the page can draw', () => {
    expect(kindOf({ primary: 'Album', secondary: ['Compilation'] })).toEqual({ kind: 'Compilation', word: a.kinds.Compilation });
    expect(kindOf({ primary: 'Album', secondary: ['Live', 'Soundtrack'] })).toEqual({ kind: 'Album', word: a.kinds.Soundtrack });
    // A live EP is an EP
    expect(kindOf({ primary: 'EP', secondary: ['Live'] })).toEqual({ kind: 'EP', word: a.kinds.EP });
    expect(kindOf({ primary: 'Single', secondary: [] })).toEqual({ kind: 'Single', word: a.kinds.Single });
    expect(kindOf({ primary: 'Other', secondary: [] })).toEqual({ kind: 'Album', word: a.kinds.Album });
    expect(kindOf({ primary: null, secondary: [] })).toBeNull();
    // "Find it…" takes a name that reads "Artist - Album" apart, when no artist stands beside it
    expect(searchOf('The Band - Stage Fright', '')).toEqual({ title: 'Stage Fright', artist: 'The Band' });
    expect(searchOf('Low - High', 'David Bowie')).toEqual({ title: 'Low - High', artist: 'David Bowie' });
    expect(searchOf('Blue', '')).toEqual({ title: 'Blue', artist: '' });
  });

  it('says when the match is not sure, and takes "It is right"', async () => {
    info = FOUND;
    const user = await open();
    const note = await screen.findByRole('note');
    // What it was taken for and why; a reason that is no doubt is not said
    expect(note.textContent).toContain(a.unsure(a.foundAs('Blue', 'Joni Mitchell'), a.reasons['close-name']));
    await user.click(within(note).getByRole('button', { name: strings.look.right }));
    await waitFor(() => expect(screen.queryByRole('note')).toBeNull());
    expect(asked('music_look_ok')).toEqual([{ key: KEY }]);
  });

  it('finds the album it really is, or says it has no match', async () => {
    info = FOUND;
    const user = await open();
    await user.click(within(await screen.findByRole('note')).getByRole('button', { name: strings.look.find }));
    const dialog = await screen.findByRole('dialog', { name: a.match.title });
    // What the library calls it is searched for at once
    await waitFor(() => expect(asked('music_search')).toEqual([{ title: 'Blue', artist: 'Joni Mitchell' }]));
    const results = await within(dialog).findByRole('list', { name: a.match.results });
    expect(within(results).getAllByRole('button').map((b) => b.textContent)).toEqual(['Blue (1971)Joni Mitchell · Album', 'Blue (1999)Third Eye Blind · Album']);
    await user.click(within(results).getByRole('button', { name: 'Blue (1999)' }));
    await waitFor(() => expect(asked('music_set_match')).toEqual([{ key: KEY, external: 'g3' }]));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: a.match.title })).toBeNull());

    // From the album's corner: "This has no match"
    await user.click(dock().getByRole('button', { name: a.link }));
    await user.click(within(await screen.findByRole('dialog', { name: a.match.title })).getByRole('button', { name: strings.match.none }));
    await waitFor(() => expect(asked('music_set_match')[1]).toEqual({ key: KEY, external: null }));
  });

  it('holds the album beside the one it was taken for, from the note of an unsure match', async () => {
    info = FOUND;
    const user = await open();
    await user.click(await screen.findByRole('button', { name: a.compare.menu }));
    const dialog = screen.getByRole('dialog', { name: a.compare.title });
    const rows = within(await within(dialog).findByRole('list', { name: a.compare.songs })).getAllByRole('listitem');
    expect(rows).toHaveLength(2);
    expect(within(rows[0]).getByRole('img', { name: defaultLabels.compareAgrees })).toBeTruthy();
    expect(within(rows[1]).getByText(defaultLabels.compareName)).toBeTruthy();
    expect(asked('music_compare')).toEqual([{ key: KEY }]);
    await user.click(within(dialog).getByRole('button', { name: strings.look.right }));
    await waitFor(() => expect(screen.queryByRole('button', { name: a.compare.menu })).toBeNull());
    expect(asked('music_look_ok')).toEqual([{ key: KEY }]);
  });

  it('lets a cover be chosen among the pictures that are here and the one online', async () => {
    const user = await open();
    await gear(user);
    await user.click(screen.getByRole('menuitem', { name: a.cover.menu }));
    const dialog = screen.getByRole('dialog', { name: a.cover.title });
    const tiles = () => within(dialog).getAllByRole('radio').map((r) => r.getAttribute('aria-label'));
    // The file that is no picture leaves; the one online comes last
    await waitFor(() => expect(tiles()).toEqual([strings.pictures.shownNow, a.cover.label('back.jpg', 1000, 1000), a.cover.label(a.cover.inSong, 1000, 1000), a.cover.label(a.cover.online, 500, 500)]));
    const save = within(dialog).getByRole<HTMLButtonElement>('button', { name: strings.pictures.save });
    expect(save.disabled).toBe(true);
    await user.click(within(dialog).getByRole('radio', { name: a.cover.label('back.jpg', 1000, 1000) }));
    const before = asked('library_cover').length;
    await user.click(save);
    await waitFor(() => expect(asked('album_cover_pick')).toEqual([{ albumId: 'a0', source: { from: 'made', hash: 'made-f1' } }]));
    // The cover on the page is asked for again
    await waitFor(() => expect(asked('library_cover').length).toBeGreaterThan(before));
  });

  it('goes back to the automatic cover', async () => {
    covers = { ...COVERS, current: 'mine', own: true, source: 'online', here: [], online: false };
    const user = await open();
    await gear(user);
    await user.click(screen.getByRole('menuitem', { name: a.cover.menu }));
    await user.click(await screen.findByRole('radio', { name: strings.pictures.theAutomatic }));
    await user.click(screen.getByRole('button', { name: strings.pictures.save }));
    await waitFor(() => expect(asked('album_cover_pick')).toEqual([{ albumId: 'a0', source: { from: 'automatic' } }]));
  });

  it('lets the edition be chosen, and given back', async () => {
    info = { ...FOUND, look: false };
    const user = await open();
    expect(await gear(user)).toEqual([strings.edit.details, a.cover.menu, a.edition]);
    await user.click(screen.getByRole('menuitem', { name: a.edition }));
    const dialog = await screen.findByRole('dialog', { name: a.editions.title });
    await waitFor(() => expect(asked('music_editions')).toEqual([{ key: KEY }]));
    // The one in use is named; nothing to save until another is picked
    expect(await within(dialog).findByText(a.editions.inUse(editionLine(EDITIONS[0])))).toBeTruthy();
    expect(editionLine(EDITIONS[1])).toBe(['1999', 'XE', 'CD', a.editions.songs(12)].join(' · '));
    const save = within(dialog).getByRole('button', { name: a.editions.save }) as HTMLButtonElement;
    expect(save.disabled).toBe(true);
    await user.click(within(dialog).getByRole('combobox', { name: new RegExp('^' + a.editions.label) }));
    await user.click(screen.getByRole('option', { name: editionLine(EDITIONS[1]) }));
    // A form: Escape does not close it
    await user.keyboard('{Escape}');
    expect(screen.getByRole('dialog', { name: a.editions.title })).toBeTruthy();
    // A save that failed is said in it, and it stays
    refused = true;
    await user.click(save);
    expect((await within(dialog).findByRole('alert')).textContent).toBe(strings.match.failed('no answer'));
    expect(screen.getByRole('dialog', { name: a.editions.title })).toBeTruthy();
    refused = false;
    await user.click(save);
    await waitFor(() => expect(asked('music_set_edition')).toEqual([{ key: KEY, release: 'e2' }, { key: KEY, release: 'e2' }]));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: a.editions.title })).toBeNull());
  });

  it('shows a song’s credits from its row menu, only for a song MusicBrainz credits someone for', async () => {
    const joni = { id: 'j', name: 'Joni Mitchell' };
    info = {
      ...FOUND,
      look: false,
      listed: [
        { track: 't1', artists: [joni], credits: { written: [{ ...joni, what: ['composer', 'lyricist'] }], produced: [joni], performers: [{ ...joni, what: ['vocals', 'piano'] }, { id: 's', name: 'Stephen Stills', what: ['bass guitar'] }] } },
        { track: 't2', artists: [joni], credits: {} },
      ],
    };
    const user = await open();
    const rowMenu = async (title: string) => {
      await user.click(await screen.findByRole('button', { name: defaultLabels.trackActions.replace('{title}', title) }));
      return screen.getAllByRole('menuitem').map((i) => i.textContent);
    };
    await waitFor(() => expect(kind()).toBe(a.kinds.Live));
    expect(await rowMenu('Song 2')).not.toContain(a.credits.open);
    await user.keyboard('{Escape}');
    expect(await rowMenu('Song 1')).toContain(a.credits.open);
    await user.click(screen.getByRole('menuitem', { name: a.credits.open }));
    const dialog = await screen.findByRole('dialog', { name: a.credits.title('Song 1') });
    const lines = [...dialog.querySelectorAll('dl > div')].map((d) => [...d.children].map((c) => c.textContent));
    expect(lines).toEqual([
      [a.credits.written, 'Joni Mitchell (music, lyrics)'],
      [a.credits.produced, 'Joni Mitchell'],
      [a.credits.performers, 'Joni Mitchell (vocals, piano)', 'Stephen Stills (bass guitar)'],
    ]);
    // It only shows: no button of its own, the corner's X closes it (and Escape)
    expect(within(dialog).getAllByRole('button')).toHaveLength(1);
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog', { name: a.credits.title('Song 1') })).toBeNull());
  });

  it('shows the whole track list, the songs that are not here greyed out and only listed', async () => {
    info = { ...FOUND, look: false, absent: [{ disc: 1, number: 2, title: 'My Old Man', secs: 213, artist: 'Joni Mitchell' }, { disc: 1, number: 5, title: 'Blue', secs: null, artist: '' }] };
    const two = [song(1), song(3)];
    await open({ ...LIBRARY, tracks: two, albums: [{ ...BLUE, trackIds: two.map((t) => t.id) }] });
    await waitFor(() => expect(document.querySelectorAll('.ps-track-list-row.is-unavailable')).toHaveLength(2));
    const rows = [...document.querySelectorAll('.ps-track-list-row')];
    expect(rows.map((r) => r.querySelector('.ps-track-info-title')?.textContent)).toEqual(['Song 1', 'My Old Man', 'Song 3', 'Blue']);
    expect(rows[1].querySelector('.ps-track-info-meta')?.textContent).toBe(a.notHere);
    // The header says how much of it is here, and the time of what can play (2 songs of 200 s; with the song of 213 s that is not here it would be 10 min)
    expect(document.querySelector('.ps-album-header-meta')?.textContent).toContain(`${a.part(2, 4)}7 min`);
    expect(document.querySelector('.mp-album-more')?.textContent ?? '').not.toContain(a.part(2, 4));
    // No play button, no menu, no heart: there is nothing to do to it
    expect(rows[1].querySelector('button')).toBeNull();
    expect(rows[0].querySelectorAll('button').length).toBeGreaterThan(1);
  });

  it('lists a song’s files when the library holds it more than once', async () => {
    const best: LibTrack = { ...song(1), copies: 1, lossless: true, kbps: 900 };
    const copy: LibTrack = { ...song(1), id: 't9', path: '\\\\?\\D:\\Old\\Blue\\01.mp3', kbps: 192, copyOf: 't1' };
    const user = await open({ ...LIBRARY, tracks: [best, song(2), song(3), copy] });
    const rowMenu = async (title: string) => {
      await user.click(await screen.findByRole('button', { name: defaultLabels.trackActions.replace('{title}', title) }));
      return screen.getAllByRole('menuitem').map((i) => i.textContent);
    };
    // The copy is not a song of its own
    expect(document.querySelectorAll('.ps-track-list-row')).toHaveLength(3);
    expect(await rowMenu('Song 2')).not.toContain(a.files.open);
    await user.keyboard('{Escape}');
    expect(await rowMenu('Song 1')).toContain(a.files.open);
    await user.click(screen.getByRole('menuitem', { name: a.files.open }));
    const dialog = await screen.findByRole('dialog', { name: a.files.title('Song 1') });
    const lines = [...dialog.querySelectorAll('dl > div')].map((d) => [...d.children].map((c) => c.textContent));
    expect(lines).toEqual([
      [a.files.plays, `FLAC · ${a.files.lossless}`, 'D:/Music/Blue/01.flac'],
      [a.files.copy(2), `MP3 · ${a.files.kbps(192)}`, 'D:\\Old\\Blue\\01.mp3'],
    ]);
  });

  it('heads each disc of an album of several', async () => {
    const two = [song(1), song(2), { ...song(3), number: 1, disc: 2 }].map((t, i) => (i < 2 ? { ...t, disc: 1 } : t));
    await open({ ...LIBRARY, tracks: two });
    expect(screen.getAllByRole('heading', { level: 3 }).map((h) => h.textContent)).toEqual([defaultLabels.disc.replace('{disc}', '1'), defaultLabels.disc.replace('{disc}', '2')]);
  });

  it('offers to find an album nothing was found for, which has no editions to pick', async () => {
    info = { ...NOTHING, state: 'none', on: true };
    const user = await open();
    expect(dock().getByRole('button', { name: a.linkFind })).toBeTruthy();
    expect(await gear(user)).toEqual([strings.edit.details, a.cover.menu]);
  });
});

describe('Settings → Online → Music', () => {
  const lookUp = () => screen.findByRole('switch', { name: new RegExp('^' + strings.online.music.lookUp) }) as Promise<HTMLInputElement>;

  it('is off at first, and asks for nothing but the switch', async () => {
    render(<OnlineSettings />);
    expect((await lookUp()).checked).toBe(false);
    expect(screen.queryByRole('button', { name: strings.online.lookUpNow })).toBeNull();
    expect(screen.queryByText(strings.online.music.foldersLabel)).toBeNull();
    // The covers switch is where it was
    expect(screen.getByRole('switch', { name: new RegExp('^' + strings.online.albumCovers) })).toBeTruthy();
  });

  it('switches on, says how far it is, and has a switch for each music folder', async () => {
    const user = userEvent.setup();
    render(<OnlineSettings />);
    await user.click(await lookUp());
    await waitFor(() => expect(asked('music_set')).toEqual([{ on: true }]));
    const words = strings.online.music;
    expect(await screen.findByText([words.matched(3), strings.online.unmatched(1), strings.online.waiting(2)].join(' · '))).toBeTruthy();
    await user.click(screen.getByRole('switch', { name: 'D:\\Music' }));
    await waitFor(() => expect(asked('music_set_place')).toEqual([{ placeId: 1, enabled: false }]));
    await user.click(screen.getByRole('button', { name: strings.online.lookUpNow }));
    await waitFor(() => expect(asked('music_lookup_now')).toHaveLength(1));
  });

  it('says why lookups stopped', async () => {
    music = { ...MUSIC_ON, trouble: 'service' };
    render(<OnlineSettings />);
    expect(await screen.findByText(strings.online.music.troubleService)).toBeTruthy();
  });

  it('lists the albums that need a look, each to compare or to find', async () => {
    music = MUSIC_ON;
    looks = [LOOK, { ...LOOK, key: 'nobody|demos', name: 'Demos', artist: '', found: null, foundArtist: null, year: null, reasons: [] }];
    const user = userEvent.setup();
    render(<OnlineSettings />);
    await user.click(await screen.findByRole('button', { name: a.look.open(1) }));
    const list = await screen.findByRole('list', { name: strings.look.title });
    const rows = within(list).getAllByRole('listitem');
    expect(rows.map((r) => r.querySelector('.ps-list-row-title')?.textContent)).toEqual([`${a.foundAs('Blue', 'Joni Mitchell')} (1971)`, strings.look.nothing]);
    expect(within(rows[0]).getByText('Blue · Joni Mitchell')).toBeTruthy();
    expect(within(rows[0]).getByText(a.reasons.several)).toBeTruthy();
    expect(rows[0].querySelector('.ps-list-row-picture--square')).toBeTruthy();
    // One that was taken for an album is compared with it; answered, and no other to compare: the list again
    await user.click(within(rows[0]).getByRole('button', { name: a.compare.open }));
    await screen.findByRole('list', { name: a.compare.songs });
    await user.click(screen.getByRole('button', { name: strings.look.right }));
    const left = await screen.findByRole('list', { name: strings.look.title });
    expect(within(left).getAllByRole('listitem')).toHaveLength(1);
    expect(asked('music_look_ok')).toEqual([{ key: KEY }]);
    // The one with no match: "Find it…" searches for what it is called here
    await user.click(within(within(left).getByRole('listitem')).getByRole('button', { name: strings.look.find }));
    await waitFor(() => expect(asked('music_search')).toEqual([{ title: 'Demos', artist: '' }]));
  });

  it('points out two albums that may be one, to join right there or to keep as two', async () => {
    music = MUSIC_ON;
    const side = (key: string, title: string, songs: number) => ({ key, albumId: key, title, artist: 'Joni Mitchell', year: null, songs });
    const pair = (n: number): AlikeAlbums => ({ from: side(`lp${n}`, `Blue ${n} LP`, 9), to: side(`cd${n}`, `Blue ${n}`, 10), shared: 8 });
    alike = [pair(1), pair(2)];
    looks = [LOOK];
    const notify = vi.fn();
    const user = userEvent.setup();
    render(
      <NotifyContext.Provider value={notify}>
        <OnlineSettings />
      </NotifyContext.Provider>,
    );
    await user.click(await screen.findByRole('button', { name: a.look.open(1) }));
    const rows = () => within(screen.getByRole('list', { name: a.look.same })).getAllByRole('listitem');
    await screen.findByRole('list', { name: a.look.same });
    expect(rows()).toHaveLength(2);
    // What was there before stands under them
    expect(within(screen.getByRole('list', { name: a.look.others })).getAllByRole('listitem')).toHaveLength(1);
    expect(within(rows()[0]).getByText(a.look.pair('Blue 1 LP', 'Blue 1'))).toBeTruthy();
    expect(within(rows()[0]).getByText(a.look.shared(8, 9))).toBeTruthy();
    // A refusal is said, and the pair stays
    refused = true;
    await user.click(within(rows()[0]).getByRole('button', { name: a.look.join }));
    expect((await screen.findByRole('alert')).textContent).toBe(strings.match.failed('no answer'));
    expect(rows()).toHaveLength(2);
    refused = false;
    await user.click(within(rows()[0]).getByRole('button', { name: a.look.join }));
    await waitFor(() => expect(rows()).toHaveLength(1));
    expect(asked('music_album_join').at(-1)).toEqual({ a: 'lp1', b: 'cd1' });
    const [said, , more] = notify.mock.calls[0] as [string, string, { action: { onClick: () => void } }];
    expect(said).toBe(a.look.joined('Blue 1'));
    more.action.onClick();
    await waitFor(() => expect(asked('music_album_part')).toEqual([{ a: 'lp1', b: 'cd1' }]));
    await user.click(within(rows()[0]).getByRole('button', { name: a.look.two }));
    await waitFor(() => expect(screen.queryByRole('list', { name: a.look.same })).toBeNull());
    expect(asked('music_album_two')).toEqual([{ a: 'lp2', b: 'cd2' }]);
  });

  it('goes through the albums that wait with the arrow keys, and Enter confirms the one that is shown', async () => {
    music = MUSIC_ON;
    looks = ['one', 'two', 'three'].map((key) => ({ ...LOOK, key, name: key }));
    const user = userEvent.setup();
    render(<OnlineSettings />);
    await user.click(await screen.findByRole('button', { name: a.look.open(1) }));
    await user.click((await screen.findAllByRole('button', { name: a.compare.open }))[1]);
    const seen = () => asked('music_compare').map((x) => x?.key);
    const songs = () => screen.findByRole('list', { name: a.compare.songs });
    await songs();
    expect(screen.getByText(a.compare.place(2, 3))).toBeTruthy();
    await user.keyboard('{ArrowRight}');
    expect(screen.getByText(a.compare.place(3, 3))).toBeTruthy();
    await user.keyboard('{ArrowRight}{ArrowLeft}');
    expect(seen()).toEqual(['two', 'three', 'one', 'three']);
    await songs();
    // Held down, Enter answers once: the next one, which opens by itself, is not confirmed unseen
    await user.keyboard('{Enter>4/}');
    await waitFor(() => expect(screen.getByText(a.compare.place(1, 2))).toBeTruthy());
    await songs();
    expect(asked('music_look_ok')).toEqual([{ key: 'three' }]);
    // Back to the list, which has the two others
    await user.click(screen.getByRole('button', { name: a.compare.back }));
    expect(within(await screen.findByRole('list', { name: strings.look.title })).getAllByRole('listitem')).toHaveLength(2);
  });
});
