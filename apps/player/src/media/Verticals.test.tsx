import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { NotifyContext } from '../shell/notify';
import { strings } from '../strings';
import { resetHistory } from './history';
import { EMPTY_LIBRARY, type LibVideo, type Library } from './library';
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
  fileName: `${title}.mp4`,
  path: `D:\\Videos\\${id}.mp4`,
  ...more,
});

const NOW = Math.floor(Date.now() / 1000);
const DAY = 86400;
const upright = { shelf: 'clip', width: 1080, height: 1920 } as const;
// As the desktop app sends them: an upright video is a clip, whatever its length.
const street = video('v1', 'Street', { ...upright, duration: 40, clipKind: 'short', path: 'D:\\Videos\\Phone\\v1.mp4', addedAt: NOW - 2 * DAY, modified: 1626523200 });
const market = video('v2', 'Market', { ...upright, duration: 75, clipKind: 'short', path: 'D:\\Videos\\Phone\\v2.mp4', addedAt: NOW - 60 * DAY });
const dance = video('v3', 'Dance', { ...upright, duration: 58, clipKind: 'web', channel: 'Up and down', uploaded: '2025-01-02', path: 'D:\\Videos\\Web\\v3.mp4', addedAt: NOW - 90 * DAY });
// Upright and long: still here, and not among the films.
const concert = video('v4', 'Concert', { ...upright, duration: 2700, path: 'D:\\Videos\\Web\\v4.mp4', addedAt: NOW - 120 * DAY });
const gone = video('v5', 'Gone', { ...upright, duration: 30, path: 'D:\\Videos\\Web\\v5.mp4', addedAt: NOW - 150 * DAY, missing: true });
const holiday = video('v6', 'Holiday', { shelf: 'clip', width: 1920, height: 1080, duration: 300 });
const heat = video('v7', 'Heat', { shelf: 'film', year: 1995, matched: true, width: 1920, height: 1080, duration: 10200 });
// A film the person says is one stays a film, whatever its shape.
const tall = video('v8', 'Tall film', { shelf: 'film', width: 1080, height: 1920, duration: 5400 });
const LIBRARY: Library = { ...EMPTY_LIBRARY, roots: ['D:\\Videos'], movies: [street, market, dance, concert, gone, holiday, heat, tall], series: [] };

const kept: { kind: string; key: string; addedAt: number }[] = [];
const invoke = vi.fn(async (cmd?: string, args?: Record<string, unknown>): Promise<unknown> => {
  if (cmd === 'library_get') return LIBRARY;
  if (cmd === 'online_status') return { tmdbKey: false };
  if (cmd === 'engine_status') return { idle: 'yes' };
  if (cmd === 'organise_list') return { labels: [], collections: [] };
  if (cmd === 'saved_list') return kept;
  if (cmd === 'history_list') return [{ path: dance.path, position: 58, duration: 58, finished: true, count: 1, lastPlayedAt: NOW }];
  if (cmd?.endsWith('_list') || cmd === 'people_find') return [];
  if (cmd === 'image_focus') return {};
  void args;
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
  kept.length = 0;
  window.localStorage.clear();
  resetHistory();
  resetSaved();
  resetOrganise();
});

type Shelf = 'movies' | 'clips' | 'verticals';
const asked = (cmd: string) => invoke.mock.calls.filter(([c]) => c === cmd).at(-1)?.[1];
const loaded = () => invoke.mock.calls.filter(([c]) => c === 'engine_load').map(([, args]) => JSON.stringify(args));
const grid = (shelf: Shelf) => screen.getByRole('list', { name: strings.streaming.views[shelf].label });
const tiles = (list: HTMLElement) => within(list).getAllByRole('button').filter((b) => b.classList.contains('ps-title-tile'));
const titles = (list: HTMLElement) => tiles(list).map((b) => b.querySelector('.ps-title-tile-title')?.textContent);
const groups = () => screen.getByRole('radiogroup', { name: strings.verticals.groupsLabel });
const group = (name: string) => within(groups()).getByRole('radio', { name });

async function open(shelf: Shelf = 'verticals') {
  const user = userEvent.setup();
  render(
    <NotifyContext.Provider value={vi.fn()}>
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

describe('The upright videos’ section', () => {
  it('has every upright clip, whatever its length, as a tall tile that is all picture; Clips and Movies have none of them', async () => {
    const user = await open();
    // The latest added first
    expect(titles(grid('verticals'))).toEqual(['Street', 'Market', 'Dance', 'Concert', 'Gone']);
    expect(tiles(grid('verticals')).every((b) => b.classList.contains('ps-title-tile--tall') && b.classList.contains('ps-title-tile--inside'))).toBe(true);
    expect(tiles(grid('verticals')).map((b) => b.querySelector('.ps-title-tile-badge')?.textContent)).toEqual(['0:40', '1:15', '0:58', '45:00', '0:30']);
    // Inside the picture, as a clip's: its length, its day, who made it
    const day = (d: Date) => d.toLocaleDateString(undefined, { dateStyle: 'medium' });
    expect(tiles(grid('verticals'))[2].querySelector('.ps-title-tile-subtitle')?.textContent).toBe(`0:58 · ${day(new Date('2025-01-02T00:00:00'))} · Up and down`);

    await user.click(screen.getByRole('radio', { name: strings.streaming.views.clips.label }));
    expect(titles(grid('clips'))).toEqual(['Holiday']);
    await user.click(screen.getByRole('radio', { name: strings.streaming.views.movies.label }));
    // What the person calls a film is one, upright or not
    expect(titles(grid('movies'))).toEqual(['Heat', 'Tall film']);
  });

  it('has groups where the others have categories: the new, the unseen, the kinds; and the liked once one is', async () => {
    const user = await open();
    // Dance was watched to its end; Street joined the library two days ago
    expect(within(groups()).getAllByRole('radio').map((r) => r.textContent)).toEqual([
      strings.verticals.groups.all, strings.verticals.groups.new, strings.verticals.groups.unseen, strings.clips.kinds.web, strings.clips.kinds.short,
    ]);
    await user.click(group(strings.verticals.groups.new));
    expect(titles(grid('verticals'))).toEqual(['Street']);
    await user.click(group(strings.verticals.groups.unseen));
    expect(titles(grid('verticals'))).toEqual(['Street', 'Market', 'Concert', 'Gone']);
    await user.click(group(strings.clips.kinds.short));
    expect(titles(grid('verticals'))).toEqual(['Street', 'Market']);
    await user.click(group(strings.verticals.groups.all));

    // Like, from a tile's menu: a list of its own, beside Saved
    await user.hover(within(grid('verticals')).getByRole('button', { name: /^Market/ }));
    await user.click(await screen.findByRole('button', { name: strings.videos.episodeMenu('Market') }));
    await user.click(screen.getByRole('menuitem', { name: strings.verticals.like }));
    await vi.waitFor(() => expect(asked('saved_set')).toEqual({ kind: 'like', key: 'v2', on: true }));
    await user.click(group(strings.verticals.groups.liked));
    expect(titles(grid('verticals'))).toEqual(['Market']);
    expect(screen.queryByRole('button', { name: strings.browse.saved })).toBeNull();
    // Taken back: the group goes with its last video, and all of them show again
    await user.hover(within(grid('verticals')).getByRole('button', { name: /^Market/ }));
    await user.click(await screen.findByRole('button', { name: strings.videos.episodeMenu('Market') }));
    await user.click(screen.getByRole('menuitem', { name: strings.verticals.unlike }));
    await vi.waitFor(() => expect(asked('saved_set')).toEqual({ kind: 'like', key: 'v2', on: false }));
    expect(within(groups()).queryByRole('radio', { name: strings.verticals.groups.liked })).toBeNull();
    expect(titles(grid('verticals'))).toHaveLength(5);
  });

  it('has no Like on a clip that is not upright', async () => {
    const user = await open('clips');
    await user.hover(within(grid('clips')).getByRole('button', { name: /^Holiday/ }));
    await user.click(await screen.findByRole('button', { name: strings.videos.episodeMenu('Holiday') }));
    expect(screen.getByRole('menuitem', { name: strings.mine.save })).toBeTruthy();
    expect(screen.queryByRole('menuitem', { name: strings.verticals.like })).toBeNull();
  });

  it('is narrowed by the folder a video is in, and by its channel, with chips', async () => {
    const user = await open();
    await user.click(screen.getByRole('button', { name: strings.browse.filters.folder }));
    expect(screen.getAllByRole('menuitemcheckbox').map((i) => i.textContent)).toEqual(['Phone2', 'Web3']);
    await user.click(screen.getByRole('menuitemcheckbox', { name: /^Phone/ }));
    expect(titles(grid('verticals'))).toEqual(['Street', 'Market']);
    await user.keyboard('{Escape}');
    await user.click(screen.getByRole('button', { name: strings.browse.clearFilters }));
    expect(titles(grid('verticals'))).toHaveLength(5);
    // Films are each in a folder of their own: no such chip there
    await user.click(screen.getByRole('radio', { name: strings.streaming.views.movies.label }));
    expect(screen.queryByRole('button', { name: strings.browse.filters.folder })).toBeNull();
  });

  it('plays what is shown as one list, from its first; a video that can’t be found is left out', async () => {
    const user = await open();
    await user.click(group(strings.clips.kinds.short));
    await user.click(screen.getByRole('button', { name: strings.verticals.playAll }));
    await vi.waitFor(() => expect(loaded().at(-1)).toContain('v1.mp4'));
    expect(screen.getByRole('button', { name: strings.verticals.shuffle })).toBeTruthy();
  });

  it('opens a video in the feed, with what is shown as its list; its own page is in its menu', async () => {
    const user = await open();
    await user.click(within(grid('verticals')).getByRole('button', { name: /Market/ }));
    await vi.waitFor(() => expect(loaded().at(-1)).toContain('v2.mp4'));
    // One whose file can't be found opens its page, which offers to find it
    await user.click(within(grid('verticals')).getByRole('button', { name: /Gone/ }));
    expect(await screen.findByRole('button', { name: strings.streaming.views.verticals.label })).toBeTruthy();
    expect(loaded().some((l) => l.includes('v5.mp4'))).toBe(false);
  });

  it('keeps a video out of the feed from its menu: it is then only in Hidden, from where it is shown again', async () => {
    const user = await open();
    expect(within(groups()).queryByRole('radio', { name: strings.verticals.groups.hidden })).toBeNull();
    await user.hover(within(grid('verticals')).getByRole('button', { name: /^Market/ }));
    await user.click(await screen.findByRole('button', { name: strings.videos.episodeMenu('Market') }));
    await user.click(screen.getByRole('menuitem', { name: strings.feed.hide }));
    await vi.waitFor(() => expect(asked('saved_set')).toEqual({ kind: 'nofeed', key: 'v2', on: true }));
    expect(titles(grid('verticals'))).toEqual(['Street', 'Dance', 'Concert', 'Gone']);
    // Hidden is the last group
    expect(within(groups()).getAllByRole('radio').at(-1)?.textContent).toBe(strings.verticals.groups.hidden);
    await user.click(group(strings.clips.kinds.short));
    expect(titles(grid('verticals'))).toEqual(['Street']);
    await user.click(group(strings.verticals.groups.hidden));
    expect(titles(grid('verticals'))).toEqual(['Market']);
    await user.hover(within(grid('verticals')).getByRole('button', { name: /^Market/ }));
    await user.click(await screen.findByRole('button', { name: strings.videos.episodeMenu('Market') }));
    await user.click(screen.getByRole('menuitem', { name: strings.feed.showAgain }));
    await vi.waitFor(() => expect(asked('saved_set')).toEqual({ kind: 'nofeed', key: 'v2', on: false }));
    // The group went with its last video: all of them show again
    expect(titles(grid('verticals'))).toHaveLength(5);
  });

  it('is where an upright video’s page says it belongs', async () => {
    const user = await open();
    await user.hover(within(grid('verticals')).getByRole('button', { name: /^Watched.*Dance|^Dance/ }));
    await user.click(await screen.findByRole('button', { name: strings.videos.episodeMenu('Dance') }));
    await user.click(screen.getByRole('menuitem', { name: strings.mine.openTitle }));
    const place = await screen.findByRole('button', { name: strings.streaming.views.verticals.label });
    await user.click(place);
    expect(titles(grid('verticals'))).toHaveLength(5);
  });

  it('says what will live there while the library has no upright video', async () => {
    const was = LIBRARY.movies;
    LIBRARY.movies = [holiday, heat];
    try {
      await open();
      expect(screen.getByText(strings.empty.verticals)).toBeTruthy();
      expect(screen.queryByRole('button', { name: strings.verticals.playAll })).toBeNull();
    } finally {
      LIBRARY.movies = was;
    }
  });
});
