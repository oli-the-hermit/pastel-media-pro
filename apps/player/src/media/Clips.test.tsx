import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { NotifyContext } from '../shell/notify';
import { strings } from '../strings';
import { resetHistory } from './history';
import { EMPTY_LIBRARY, type LibSeries, type LibVideo, type Library } from './library';
import { resetOrganise } from './organise';
import { OrganiseDialogs } from './OrganiseDialogs';
import { PlaybackProvider } from './playback';
import { resetSaved } from './saved';
import { StreamingPage } from './StreamingPage';

const video = (id: string, title: string, more: Partial<LibVideo> = {}): LibVideo => ({
  id,
  title,
  year: null,
  season: null,
  episode: null,
  episodeTitle: null,
  fileName: `${title}.mkv`,
  path: `D:\\Videos\\${id}.mkv`,
  ...more,
});

// As the desktop app sends them: each on its shelf, a clip with its kind when it has one, a film with its extras.
const trailer = video('v20', 'Heat', { shelf: 'clip', extraKind: 'trailer', duration: 151, fileName: 'Heat (1995)-trailer.mp4' });
const making = video('v21', 'Making of', { shelf: 'clip', extraKind: 'other', duration: 1800 });
const heat = video('v1', 'Heat', { year: 1995, matched: true, duration: 10200, shelf: 'film', extras: [trailer, making] });
const ronin = video('v2', 'Ronin', { year: 1998, duration: 7300, shelf: 'film' });
const talk = video('v3', 'Talk', { year: 2024, duration: 2700, shelf: 'clip', clipKind: 'web', channel: 'Slow Talks', uploaded: '2024-03-09', url: 'https://example.org/watch?v=a1' });
const walk = video('v4', 'Walk', { year: 2023, duration: 1260, shelf: 'clip', clipKind: 'web', channel: 'Slow Walks' });
const song = video('v5', 'Song', { year: 2019, duration: 240, shelf: 'clip', clipKind: 'music', channel: 'SomeBandVEVO', artist: 'Some Band' });
// Not downloaded with its day: its file's own (17 July 2021) stands in.
const holiday = video('v6', 'Holiday', { duration: 300, shelf: 'clip', modified: 1626523200 });
// A series with an extra of its own: a file the person said is its.
const pilot = video('v30', 'Dark', { season: 1, episode: 1, episodeTitle: 'Secrets', duration: 3000 });
const teaser = video('v31', 'Teaser', { shelf: 'clip', extraKind: 'trailer', duration: 90 });
const dark = { id: 's0', key: 'dark', title: 'Dark', year: 2017, genres: [], categories: [], matched: false, episodes: [pilot], extras: [teaser] } as unknown as LibSeries;
const LIBRARY: Library = { ...EMPTY_LIBRARY, roots: ['D:\\Videos'], movies: [heat, ronin, talk, walk, song, holiday], series: [dark] };

// The desktop app's commands: the page is given a stand-in, which hands out the library and answers the rest with nothing.
const invoke = vi.fn(async (cmd?: string, _args?: Record<string, unknown>): Promise<unknown> => {
  if (cmd === 'library_get') return LIBRARY;
  if (cmd === 'online_status') return { tmdbKey: false };
  if (cmd === 'engine_status') return { idle: 'yes' };
  if (cmd === 'organise_list') return { labels: [], collections: [] };
  if (cmd?.endsWith('_list') || cmd === 'people_find') return [];
  if (cmd === 'image_focus') return {};
  if (cmd === 'edit_get') return { fields: {}, categories: null };
  if (cmd === 'pictures_get')
    return ['poster', 'backdrop'].map((role) => ({ role, current: `${role}-now`, automatic: `${role}-now`, own: false, source: null, tone: null, automaticTone: null, tmdb: [], chosen: null, frames: true, made: true }));
  if (cmd === 'picture_frames') return [];
  return null;
});
type Internals = { __TAURI_INTERNALS__?: unknown };
beforeAll(() => {
  (window as Internals).__TAURI_INTERNALS__ = { invoke, transformCallback: () => 1, unregisterCallback: () => {}, metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } } };
});
afterAll(() => {
  delete (window as Internals).__TAURI_INTERNALS__;
});
beforeEach(() => {
  invoke.mockClear();
  notify.mockClear();
  window.localStorage.clear();
  resetHistory();
  resetSaved();
  resetOrganise();
});

/** What a command was last called with. */
const asked = (cmd: string) => invoke.mock.calls.filter(([c]) => c === cmd).at(-1)?.[1];
const grid = (shelf: 'movies' | 'clips' | 'series') => screen.getByRole('list', { name: strings.streaming.views[shelf].label });
const tiles = (list: HTMLElement) => within(list).getAllByRole('button').filter((b) => b.classList.contains('ps-title-tile'));
const titles = (list: HTMLElement) => tiles(list).map((b) => b.querySelector('.ps-title-tile-title')?.textContent);
const seconds = (list: HTMLElement) => tiles(list).map((b) => b.querySelector('.ps-title-tile-subtitle')?.textContent ?? '');

/** What the page says in passing (a toast in the app). */
const notify = vi.fn();
async function open(shelf: 'movies' | 'clips' | 'series') {
  const user = userEvent.setup();
  render(
    <NotifyContext.Provider value={notify}>
      <PlaybackProvider>
        <OrganiseDialogs>
          <StreamingPage library={LIBRARY} />
        </OrganiseDialogs>
      </PlaybackProvider>
    </NotifyContext.Provider>,
  );
  await user.click(screen.getByRole('radio', { name: strings.streaming.views[shelf].label }));
  return user;
}
/** A title's page, from its tile on a shelf. */
async function page(shelf: 'movies' | 'clips' | 'series', name: RegExp) {
  const user = await open(shelf);
  await user.click(within(grid(shelf)).getByRole('button', { name }));
  return user;
}
/** Edit details’ Type tab for the title whose page is open: what the file is, and where it belongs. */
async function whatIsThis(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole('button', { name: strings.edit.menu }));
  await user.click(screen.getByRole('menuitem', { name: strings.edit.details }));
  const dialog = await screen.findByRole('dialog', { name: strings.edit.title });
  await user.click(within(dialog).getByRole('tab', { name: strings.edit.tabs.type }));
  return dialog;
}

describe('The Clips shelf', () => {
  it('has the kinds of its clips as tabs, where films have their categories, and wide tiles that are all picture', async () => {
    const user = await open('clips');
    const tabs = () => screen.getByRole('radiogroup', { name: strings.clips.kindsLabel });
    // Only the kinds some clip is of, in their own order; a clip with no kind is under All alone
    expect(within(tabs()).getAllByRole('radio').map((r) => r.textContent)).toEqual([strings.clips.all, strings.clips.kinds.music, strings.clips.kinds.web]);
    expect(screen.queryByRole('radiogroup', { name: strings.streaming.categoriesLabel })).toBeNull();
    expect(grid('clips').classList.contains('ps-title-grid--wide')).toBe(true);
    expect(titles(grid('clips'))).toEqual(['Holiday', 'Song', 'Talk', 'Walk']);
    // Inside the picture: the length, the day (it was put online, else the file's own, else the year), and who made it:
    // a music video's artist, a downloaded video's channel
    const day = (d: Date) => d.toLocaleDateString(undefined, { dateStyle: 'medium' });
    expect(seconds(grid('clips'))).toEqual([`5:00 · ${day(new Date(1626523200000))}`, '4:00 · 2019 · Some Band', `45:00 · ${day(new Date('2024-03-09T00:00:00'))} · Slow Talks`, '21:00 · 2023 · Slow Walks']);
    // At rest the picture has its length at its corner, and nothing under it
    expect(tiles(grid('clips')).map((b) => [b.classList.contains('ps-title-tile--inside'), b.querySelector('.ps-title-tile-badge')?.textContent])).toEqual([[true, '5:00'], [true, '4:00'], [true, '45:00'], [true, '21:00']]);

    await user.click(within(tabs()).getByRole('radio', { name: strings.clips.kinds.web }));
    expect(titles(grid('clips'))).toEqual(['Talk', 'Walk']);
    // Kept while another shelf is open, as a category is; films stay posters and have no such tabs
    await user.click(screen.getByRole('radio', { name: strings.streaming.views.movies.label }));
    expect(screen.queryByRole('radiogroup', { name: strings.clips.kindsLabel })).toBeNull();
    expect(grid('movies').classList.contains('ps-title-grid--wide')).toBe(false);
    expect(titles(grid('movies'))).toEqual(['Heat', 'Ronin']);
    await user.click(screen.getByRole('radio', { name: strings.streaming.views.clips.label }));
    expect(within(tabs()).getByRole('radio', { name: strings.clips.kinds.web }).getAttribute('aria-checked')).toBe('true');
    await user.click(within(tabs()).getByRole('radio', { name: strings.clips.all }));
    expect(titles(grid('clips'))).toHaveLength(4);
  });

  it('lets a clip’s picture be chosen from its tile: the one picture, among frames of the video and an image', async () => {
    const user = await open('clips');
    const tile = within(grid('clips')).getByRole('button', { name: /^Holiday/ });
    await user.hover(tile);
    await user.click(await screen.findByRole('button', { name: strings.videos.episodeMenu('Holiday') }));
    await user.click(screen.getByRole('menuitem', { name: strings.pictures.menuOne }));
    const dialog = await screen.findByRole('dialog', { name: strings.pictures.titleOne });
    // Over the page, not inside the tile's corner (its blurred patch would keep a dialog within it)
    expect(dialog.closest('.ps-title-tile-frame')).toBeNull();
    expect(asked('pictures_get')).toEqual({ what: { kind: 'movie', key: holiday.path } });
    // The wide picture alone: a clip's tile shows no poster
    expect(await within(dialog).findByRole('radiogroup', { name: strings.pictures.roles.backdrop })).toBeTruthy();
    expect(within(dialog).queryByRole('radio', { name: strings.pictures.roles.poster })).toBeNull();
    expect(within(dialog).getByRole('button', { name: strings.pictures.choose })).toBeTruthy();
  });

  it('has no such item on a film’s tile: its pictures are chosen on its page', async () => {
    const user = await open('movies');
    const film = within(grid('movies')).getByRole('button', { name: /^Ronin/ });
    await user.hover(film);
    await user.click(await screen.findByRole('button', { name: strings.videos.episodeMenu('Ronin') }));
    expect(screen.getByRole('menuitem', { name: strings.details.menu })).toBeTruthy();
    expect(screen.queryByRole('menuitem', { name: strings.pictures.menuOne })).toBeNull();
  });

  it('narrows clips by their channel with a chip, and finds one by its channel or its artist', async () => {
    const user = await open('clips');
    await user.click(screen.getByRole('button', { name: strings.browse.filters.channel }));
    expect(screen.getAllByRole('menuitemcheckbox').map((i) => i.textContent)).toEqual(['Slow Talks1', 'Slow Walks1', 'SomeBandVEVO1']);
    await user.click(screen.getByRole('menuitemcheckbox', { name: /^Slow Talks/ }));
    await user.click(screen.getByRole('menuitemcheckbox', { name: /^Slow Walks/ }));
    expect(titles(grid('clips'))).toEqual(['Talk', 'Walk']);
    await user.keyboard('{Escape}');
    expect(screen.getByRole('button', { name: `${strings.browse.filters.channel}: Slow Talks, Slow Walks` })).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.browse.clearFilters }));

    const search = screen.getByRole('combobox', { name: strings.streaming.search });
    await user.type(search, 'some band');
    expect(titles(grid('clips'))).toEqual(['Song']);
    await user.clear(search);
    await user.type(search, 'slow');
    expect(titles(grid('clips'))).toEqual(['Talk', 'Walk']);
    await user.clear(search);
    // No film names a channel: nothing to choose from there
    await user.click(screen.getByRole('radio', { name: strings.streaming.views.movies.label }));
    expect(screen.queryByRole('button', { name: strings.browse.filters.channel })).toBeNull();
  });

  it('says the kind of the clips that are ticked, all at once', async () => {
    const user = await open('clips');
    await user.click(screen.getByRole('button', { name: strings.organise.select }));
    const bar = () => screen.getByRole('group', { name: /selected$|^Select titles$/ });
    // Nothing ticked: nothing to say it of
    expect(within(bar()).queryByRole('button', { name: strings.clips.setKind })).toBeNull();
    await user.click(within(grid('clips')).getByRole('button', { name: /^Holiday/ }));
    await user.click(within(grid('clips')).getByRole('button', { name: /^Walk/ }));
    await user.click(within(bar()).getByRole('button', { name: strings.clips.setKind }));
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual([strings.clips.one.music, strings.clips.one.web, strings.clips.one.home, strings.clips.one.short, strings.clips.notSaid]);
    await user.click(screen.getByRole('menuitem', { name: strings.clips.one.home }));
    expect(asked('clip_kind_set')).toEqual({ paths: [holiday.path, walk.path], kind: 'home' });
    // "Not said" lets the app say again
    await user.click(within(bar()).getByRole('button', { name: strings.clips.setKind }));
    await user.click(screen.getByRole('menuitem', { name: strings.clips.notSaid }));
    expect(asked('clip_kind_set')).toEqual({ paths: [holiday.path, walk.path], kind: null });
    // Films have no kinds
    await user.keyboard('{Escape}');
    await user.click(screen.getByRole('radio', { name: strings.streaming.views.movies.label }));
    await user.click(screen.getByRole('button', { name: strings.organise.select }));
    await user.click(within(grid('movies')).getByRole('button', { name: /^Heat/ }));
    expect(within(bar()).queryByRole('button', { name: strings.clips.setKind })).toBeNull();
  });
});

describe('A clip’s page', () => {
  it('says its kind over its name, who put it online and when, and opens its page or copies the link to it', async () => {
    const user = await page('clips', /^Talk/);
    expect(screen.getByRole('heading', { name: 'Talk' })).toBeTruthy();
    expect(screen.getByText(strings.clips.one.web)).toBeTruthy();
    expect(document.querySelector('.ps-title-header-facts')?.textContent).toBe(`Slow Talks · ${strings.clips.uploaded('2024-03-09')} · 45 min`);
    await user.click(screen.getByRole('button', { name: strings.clips.copyLink }));
    expect(await navigator.clipboard.readText()).toBe('https://example.org/watch?v=a1');
    // Its page opens in the computer's browser: the app is told which file, never an address
    await user.click(screen.getByRole('button', { name: strings.clips.openPage }));
    expect(asked('clip_page_open')).toEqual({ path: talk.path });
  });

  it('says so when its page could not be opened', async () => {
    const user = await page('clips', /^Talk/);
    const usual = invoke.getMockImplementation()!;
    invoke.mockImplementation(async (cmd, args) => (cmd === 'clip_page_open' ? Promise.reject('no browser') : usual(cmd, args)));
    try {
      await user.click(screen.getByRole('button', { name: strings.clips.openPage }));
      await vi.waitFor(() => expect(notify).toHaveBeenCalledWith(strings.clips.pageFailed('no browser'), 'error'));
    } finally {
      invoke.mockImplementation(usual);
    }
  });

  it('is plainly a clip when nothing more is known of it, with no link to copy', async () => {
    await page('clips', /^Holiday/);
    expect(screen.getByRole('heading', { name: 'Holiday' })).toBeTruthy();
    expect(screen.getByText(strings.videos.clip)).toBeTruthy();
    expect(screen.queryByRole('button', { name: strings.clips.copyLink })).toBeNull();
    expect(screen.queryByRole('button', { name: strings.clips.openPage })).toBeNull();
    expect(screen.queryByRole('region', { name: strings.clips.extras })).toBeNull();
  });
});

describe('Edit details, Type', () => {
  it('gives a clip its kind', async () => {
    const user = await page('clips', /^Holiday/);
    const dialog = await whatIsThis(user);
    expect(within(dialog).getAllByRole('radio').map((r) => r.textContent)).toEqual([strings.mark.kinds.movie, strings.mark.kinds.episode, strings.mark.kinds.clip, strings.mark.kinds.extra]);
    expect(within(dialog).getByRole('radio', { name: strings.mark.kinds.clip }).getAttribute('aria-checked')).toBe('true');
    const kind = within(dialog).getByRole('combobox', { name: strings.clips.kind });
    expect(kind.textContent).toContain(strings.clips.notSaid);
    await user.click(kind);
    await user.click(screen.getByRole('option', { name: strings.clips.one.home }));
    await user.click(within(dialog).getByRole('button', { name: strings.mark.save }));
    await vi.waitFor(() => expect(asked('clip_kind_set')).toEqual({ paths: [holiday.path], kind: 'home' }));
    expect(asked('video_mark')).toEqual({ files: [{ path: holiday.path, season: null, episode: null }], what: { kind: 'clip', title: null, year: null, series: null } });
    expect(asked('extra_set')).toBeUndefined();
  });

  it('has no kind to choose for a film', async () => {
    const user = await page('movies', /^Ronin/);
    const dialog = await whatIsThis(user);
    expect(within(dialog).getByRole('radio', { name: strings.mark.kinds.movie }).getAttribute('aria-checked')).toBe('true');
    expect(within(dialog).queryByRole('combobox', { name: strings.clips.kind })).toBeNull();
  });

  it('makes a file an extra of a film picked from the library', async () => {
    const user = await page('clips', /^Holiday/);
    const dialog = await whatIsThis(user);
    await user.click(within(dialog).getByRole('radio', { name: strings.mark.kinds.extra }));
    const save = within(dialog).getByRole('button', { name: strings.mark.save });
    // The library's films and series, not its clips; nothing is saved before one is picked
    const films = await within(dialog).findAllByRole('checkbox');
    expect(films.map((f) => f.closest('label')?.textContent ?? f.getAttribute('aria-label'))).toEqual([expect.stringContaining('Dark'), expect.stringContaining('Heat'), expect.stringContaining('Ronin')]);
    expect(save).toHaveProperty('disabled', true);
    await user.type(within(dialog).getByPlaceholderText(strings.clips.findFilm), 'hea');
    await user.click(within(dialog).getByRole('checkbox', { name: /Heat/ }));
    expect(save).toHaveProperty('disabled', false);
    await user.click(save);
    await vi.waitFor(() => expect(asked('extra_set')).toEqual({ path: holiday.path, of: heat.path }));
    // It stays what it is called: only where it is shown changes
    expect(asked('video_mark')).toBeUndefined();
  });

  it('makes a file an extra of a series, named by one of its episodes', async () => {
    const user = await page('clips', /^Holiday/);
    const dialog = await whatIsThis(user);
    await user.click(within(dialog).getByRole('radio', { name: strings.mark.kinds.extra }));
    await user.click(await within(dialog).findByRole('checkbox', { name: /Dark/ }));
    await user.click(within(dialog).getByRole('button', { name: strings.mark.save }));
    await vi.waitFor(() => expect(asked('extra_set')).toEqual({ path: holiday.path, of: pilot.path }));
  });
});

describe('A series’ extras', () => {
  it('are a row on its page, as a film’s are', async () => {
    const user = await page('series', /^Dark/);
    const row = await screen.findByRole('region', { name: strings.clips.extras });
    expect(titles(row)).toEqual(['Teaser']);
    expect(seconds(row)).toEqual([`${strings.clips.extra.trailer} · 2 min`]);
    await user.click(within(row).getByRole('button', { name: strings.clips.extraMenu('Teaser') }));
    await user.click(screen.getByRole('menuitem', { name: strings.clips.notExtra }));
    await vi.waitFor(() => expect(asked('extra_set')).toEqual({ path: teaser.path, of: null }));
  });
});

describe('A film’s extras', () => {
  it('are a row on its page, each named for what it is; a click plays one, and its menu takes it back to the Clips shelf', async () => {
    const user = await page('movies', /^Heat/);
    const row = screen.getByRole('region', { name: strings.clips.extras });
    expect(titles(row)).toEqual(['Heat', 'Making of']);
    expect(seconds(row)).toEqual([`${strings.clips.extra.trailer} · 3 min`, `${strings.clips.extra.other} · 30 min`]);
    // They are on no shelf
    expect(LIBRARY.movies).not.toContain(trailer);

    await user.click(within(row).getByRole('button', { name: strings.clips.extraMenu('Making of') }));
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual([strings.videos.play, strings.clips.notExtra]);
    await user.click(screen.getByRole('menuitem', { name: strings.clips.notExtra }));
    await vi.waitFor(() => expect(asked('extra_set')).toEqual({ path: making.path, of: null }));

    await user.click(tiles(row)[0]);
    await vi.waitFor(() => expect(invoke.mock.calls.some(([cmd, args]) => cmd === 'engine_load' && JSON.stringify(args).includes('v20'))).toBe(true));
  });

  it('are not there for a film that has none', async () => {
    await page('movies', /^Ronin/);
    expect(screen.getByRole('heading', { name: 'Ronin' })).toBeTruthy();
    expect(screen.queryByRole('region', { name: strings.clips.extras })).toBeNull();
  });
});
