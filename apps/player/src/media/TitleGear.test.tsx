import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { strings } from '../strings';
import type { EditState } from './corrections';
import { EMPTY_LIBRARY, type LibVideo, type Library } from './library';
import { PlaybackProvider } from './playback';
import { StreamingPage } from './StreamingPage';

// The dock's gear is the desktop app's: the page is given a stand-in for it, which answers every command with nothing.
const EDIT: EditState = { fields: { title: { value: 'Heat', automatic: 'Heat', own: false } }, categories: null };
const invoke = vi.fn(async (cmd?: string, _args?: Record<string, unknown>): Promise<unknown> => {
  if (cmd === 'online_status') return { tmdbKey: true };
  // The engine plays nothing
  if (cmd === 'engine_status') return { idle: 'yes' };
  if (cmd === 'edit_get') return EDIT;
  if (cmd?.endsWith('_list') || cmd === 'people_find') return [];
  if (cmd === 'image_focus') return {};
  return null;
});
type Internals = { __TAURI_INTERNALS__?: unknown };
beforeAll(() => {
  (window as Internals).__TAURI_INTERNALS__ = { invoke, transformCallback: () => 1, unregisterCallback: () => {}, metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } } };
});
afterAll(() => {
  delete (window as Internals).__TAURI_INTERNALS__;
});
beforeEach(() => invoke.mockClear());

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

const LIBRARY: Library = {
  ...EMPTY_LIBRARY,
  roots: ['D:\\Videos'],
  movies: [video('v1', 'Heat', { year: 1995, matched: true, duration: 10000 }), video('v2', 'Home video', { duration: 10000 })],
  series: [{ id: 's0', key: 'dark', title: 'Dark', episodes: [video('v3', 'Dark', { season: 1, episode: 1, episodeTitle: 'Secrets' })] }],
};

async function open(view: 'movies' | 'series', tile: RegExp) {
  const user = userEvent.setup();
  render(
    <PlaybackProvider>
      <StreamingPage library={LIBRARY} />
    </PlaybackProvider>,
  );
  await user.click(screen.getByRole('radio', { name: strings.streaming.views[view].label }));
  await user.click(within(screen.getByRole('list', { name: strings.streaming.views[view].label })).getByRole('button', { name: tile }));
  return user;
}

const items = () => screen.getAllByRole('menuitem').map((i) => i.textContent);
/** What a command was last called with. */
const asked = (cmd: string) => invoke.mock.calls.filter(([c]) => c === cmd).at(-1)?.[1];

describe('The gear on a title page', () => {
  it('is a menu on a film: Edit details (which holds the file’s type too), and Refresh for one TMDB knows', async () => {
    const user = await open('movies', /Heat/);
    await user.click(await screen.findByRole('button', { name: strings.edit.menu }));
    expect(items()).toEqual([strings.versions.menu, strings.details.menu, strings.edit.details, strings.pictures.menu, strings.organise.labelsMenu, strings.organise.collectionsMenu, strings.privacy.markNsfw, strings.edit.refresh, strings.removed.menu]);
    await user.click(screen.getByRole('menuitem', { name: strings.edit.refresh }));
    expect(asked('title_refresh')).toEqual({ kind: 'movie', key: 'D:\\Videos\\v1.mkv' });
  });

  it('opens Edit details for the film, and has no Refresh for a title TMDB doesn’t know', async () => {
    const user = await open('movies', /Home video/);
    await user.click(await screen.findByRole('button', { name: strings.edit.menu }));
    expect(items()).toEqual([strings.versions.menu, strings.details.menu, strings.edit.details, strings.pictures.menu, strings.organise.labelsMenu, strings.organise.collectionsMenu, strings.privacy.markNsfw, strings.removed.menu]);
    await user.click(screen.getByRole('menuitem', { name: strings.edit.details }));
    expect(await screen.findByRole('dialog', { name: strings.edit.title })).toBeTruthy();
    expect(asked('edit_get')).toEqual({ what: { kind: 'movie', key: 'D:\\Videos\\v2.mkv' } });
  });

  it('opens a film’s files from the menu, and removes the film from the library once the person says so', async () => {
    const user = await open('movies', /Home video/);
    await user.click(await screen.findByRole('button', { name: strings.edit.menu }));
    await user.click(screen.getByRole('menuitem', { name: strings.versions.menu }));
    // Files is a tab of Edit details: the menu opens the dialog on it
    const files = await screen.findByRole('dialog', { name: strings.edit.title });
    expect(within(files).getByRole('tab', { name: strings.edit.tabs.files }).getAttribute('aria-selected')).toBe('true');
    // Each change is kept at once: it ends with Done
    await user.click(within(files).getByRole('button', { name: strings.organise.done }));
    await user.click(screen.getByRole('button', { name: strings.edit.menu }));
    await user.click(screen.getByRole('menuitem', { name: strings.removed.menu }));
    const ask = await screen.findByRole('dialog', { name: strings.removed.menu });
    // Asked first, and told that nothing is deleted
    expect(within(ask).getByText(/nothing is deleted from your disk/)).toBeTruthy();
    expect(asked('file_remove')).toBeUndefined();
    // A question: Escape closes it, and nothing is removed
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog', { name: strings.removed.menu })).toBeNull());
    expect(asked('file_remove')).toBeUndefined();
    await user.click(screen.getByRole('button', { name: strings.edit.menu }));
    await user.click(screen.getByRole('menuitem', { name: strings.removed.menu }));
    await user.click(within(await screen.findByRole('dialog', { name: strings.removed.menu })).getByRole('button', { name: strings.removed.confirm }));
    expect(asked('file_remove')).toEqual({ paths: ['D:\\Videos\\v2.mkv'] });
  });

  it('removes a series with every episode of it', async () => {
    const user = await open('series', /Dark/);
    await user.click(await screen.findByRole('button', { name: strings.edit.menu }));
    await user.click(screen.getByRole('menuitem', { name: strings.removed.menu }));
    await user.click(within(await screen.findByRole('dialog', { name: strings.removed.menu })).getByRole('button', { name: strings.removed.confirm }));
    expect(asked('file_remove')).toEqual({ paths: ['D:\\Videos\\v3.mkv'] });
  });

  it('has no Details and no Files in the dock: what is read from the file is a tab of Edit details', async () => {
    const user = await open('movies', /Home video/);
    const dock = await screen.findByRole('group', { name: strings.videos.tools });
    expect(within(dock).queryByRole('button', { name: strings.versions.title })).toBeNull();
    expect(within(dock).queryByRole('button', { name: strings.details.title })).toBeNull();
    await user.click(within(dock).getByRole('button', { name: strings.edit.menu }));
    await user.click(screen.getByRole('menuitem', { name: strings.details.menu }));
    const dialog = await screen.findByRole('dialog', { name: strings.edit.title });
    expect(within(dialog).getAllByRole('tab').map((t) => t.textContent)).toEqual([strings.edit.tabs.details, strings.edit.tabs.type, strings.edit.tabs.files, strings.edit.tabs.info]);
    expect(within(dialog).getByRole('tab', { name: strings.edit.tabs.info }).getAttribute('aria-selected')).toBe('true');
    // The file is read once the tab shows
    await waitFor(() => expect(asked('video_details')).toEqual({ path: 'D:\\Videos\\v2.mkv' }));
  });

  it('opens an episode’s files from its row', async () => {
    const user = await open('series', /Dark/);
    await user.click(screen.getByRole('button', { name: strings.videos.episodeMenu(strings.videos.episodeRow(1, 'Secrets')) }));
    await user.click(screen.getByRole('menuitem', { name: strings.versions.menu }));
    const dialog = await screen.findByRole('dialog', { name: strings.edit.title });
    expect(within(dialog).getAllByRole('tab').map((t) => t.textContent)).toEqual([strings.edit.tabs.details, strings.edit.tabs.type, strings.edit.tabs.files, strings.edit.tabs.info]);
    expect(within(dialog).getByRole('tab', { name: strings.edit.tabs.files }).getAttribute('aria-selected')).toBe('true');
    expect(within(dialog).getByText(strings.versions.hintEpisodeOne)).toBeTruthy();
    expect(within(dialog).getAllByRole('listitem')).toHaveLength(1);
  });

  it('edits a series, and an episode from its row', async () => {
    const user = await open('series', /Dark/);
    await user.click(await screen.findByRole('button', { name: strings.edit.menu }));
    expect(items()).toEqual([strings.edit.details, strings.pictures.menu, strings.organise.labelsMenu, strings.organise.collectionsMenu, strings.privacy.markNsfw, strings.removed.menu]);
    // A series' Edit details has the tabs a film's has, but Files: its Type is said of all its episodes
    await user.click(screen.getByRole('menuitem', { name: strings.edit.details }));
    const whole = await screen.findByRole('dialog', { name: strings.edit.title });
    expect(within(whole).getAllByRole('tab').map((t) => t.textContent)).toEqual([strings.edit.tabs.details, strings.edit.tabs.type]);
    await user.click(within(whole).getByRole('tab', { name: strings.edit.tabs.type }));
    expect(within(whole).getByRole('radio', { name: strings.mark.kindsMany.episode }).getAttribute('aria-checked')).toBe('true');
    await user.click(within(whole).getByRole('button', { name: 'Close' }));
    await user.click(screen.getByRole('button', { name: strings.videos.episodeMenu(strings.videos.episodeRow(1, 'Secrets')) }));
    expect(items()).toEqual([strings.mine.markWatched, strings.versions.menu, strings.details.menu, strings.edit.details, strings.pictures.menuOne, strings.privacy.markNsfw]);
    await user.click(screen.getByRole('menuitem', { name: strings.edit.details }));
    expect(await screen.findByRole('dialog', { name: strings.edit.title })).toBeTruthy();
    expect(asked('edit_get')).toEqual({ what: { kind: 'episode', key: 'D:\\Videos\\v3.mkv' } });
  });
});
