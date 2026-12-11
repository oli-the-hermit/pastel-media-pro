import { cleanup, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { NotifyContext } from '../shell/notify';
import { strings } from '../strings';
import type { ClipKind, LibSeries, LibVideo, Library } from './library';
import type { EditState, Mark, MarkedFile } from './corrections';
import { EditDialog, type EditTarget } from './EditDialog';

const calls = vi.hoisted(() => ({
  get: vi.fn(), mark: vi.fn(), extra: vi.fn(), clipKind: vi.fn(), unmark: vi.fn(), forget: vi.fn(),
  library: { movies: [] as LibVideo[], series: [] as LibSeries[] },
}));
vi.mock('./corrections', async (original) => ({
  ...(await original<typeof import('./corrections')>()),
  editGet: () => calls.get() as Promise<EditState>,
  markVideos: (files: MarkedFile[], what: Mark) => calls.mark(files, what) as Promise<string | null>,
  setExtra: (path: string, of: string | null) => calls.extra(path, of) as Promise<void>,
  setClipKind: (paths: string[], kind: ClipKind | null) => calls.clipKind(paths, kind) as Promise<void>,
  unmarkVideo: (path: string) => calls.unmark(path) as Promise<void>,
  forgetExtra: (path: string) => calls.forget(path) as Promise<void>,
}));
vi.mock('./library', async (original) => {
  const real = await original<typeof import('./library')>();
  // One object for one list of films and series, as the real library is.
  let read: Library | undefined;
  const library = () =>
    read?.movies === calls.library.movies && read.series === calls.library.series ? read : (read = { ...real.EMPTY_LIBRARY, movies: calls.library.movies, series: calls.library.series });
  return { ...real, useLibrary: library, usePosters: (hashes: unknown[]) => hashes.map(() => null) };
});

const DETAILS: EditState = { fields: { title: { value: 'Kite', automatic: 'Kite', own: false } }, categories: null };

const film = (more: Partial<LibVideo> = {}): LibVideo => ({ id: 'v1', title: 'Heat', year: 1995, season: null, episode: null, episodeTitle: null, fileName: 'Heat.mkv', path: 'D:/Films/Heat.mkv', shelf: 'film', ...more });
const episode = (n: number, more: Partial<LibVideo> = {}): LibVideo => ({
  id: `e${n}`, title: 'Kite Extras', year: null, season: 1, episode: n, episodeTitle: null, fileName: `Kite Extras ${n}.mkv`, path: `D:/TV/Kite/Kite Extras ${n}.mkv`, ...more,
});
const kite: LibSeries = { id: 's0', key: 'kite extras', title: 'Kite Extras', episodes: [episode(1), episode(2), episode(3)] };
const dark: LibSeries = { id: 's1', key: 'dark', title: 'Dark', episodes: [episode(1, { id: 'd1', title: 'Dark', path: 'D:/TV/Dark/Dark 1.mkv', fileName: 'Dark 1.mkv' })] };
const heat = film();

const PATHS = kite.episodes.map((e) => e.path);
const ALONE = PATHS.map((path) => ({ path, season: null, episode: null }));
const NUMBERED = PATHS.map((path, i) => ({ path, season: 1, episode: i + 1 }));

function open(target: EditTarget, library: { movies?: LibVideo[]; series?: LibSeries[] } = {}) {
  calls.library.movies = library.movies ?? [];
  calls.library.series = library.series ?? [];
  const notify = vi.fn();
  const onClose = vi.fn();
  const onMarked = vi.fn();
  render(
    <NotifyContext.Provider value={notify}>
      <EditDialog target={target} onClose={onClose} onMarked={onMarked} />
    </NotifyContext.Provider>,
  );
  return { user: userEvent.setup(), notify, onClose, onMarked };
}

const tabs = () => screen.getAllByRole('tab').map((t) => t.textContent);
const save = () => screen.getByRole('button', { name: strings.mark.save });
const kindOf = (name: string) => screen.getByRole('radio', { name });
const { details, type, files } = strings.edit.tabs;

/** A series' Edit details, on its Type tab. */
const ofSeries = (series: LibSeries, library: { movies?: LibVideo[]; series?: LibSeries[] } = {}) =>
  open({ kind: 'show', key: series.key ?? '', name: series.title, series, tab: 'type' }, { series: [series], ...library });

describe('Edit details’ tabs', () => {
  beforeEach(() => {
    for (const call of [calls.get, calls.mark, calls.extra, calls.clipKind, calls.unmark, calls.forget]) call.mockReset();
    calls.get.mockResolvedValue(DETAILS);
    calls.mark.mockResolvedValue(null);
    for (const call of [calls.extra, calls.clipKind, calls.unmark, calls.forget]) call.mockResolvedValue(undefined);
  });

  it('are the same for every title of a kind: a film and an episode have three, a clip and a series two', async () => {
    open({ kind: 'movie', key: heat.path, name: 'Heat', file: { video: heat } });
    await screen.findByLabelText(strings.edit.fields.title);
    expect(tabs()).toEqual([details, type, files]);
    expect(screen.getByRole('tab', { name: details }).getAttribute('aria-selected')).toBe('true');
    cleanup();

    open({ kind: 'episode', key: kite.episodes[0].path, name: 'Episode 1', file: { video: kite.episodes[0], series: kite } }, { series: [kite] });
    expect(tabs()).toEqual([details, type, files]);
    cleanup();

    const clip = film({ id: 'c1', shelf: 'clip', fileName: 'clip.mp4', path: 'D:/Clips/clip.mp4' });
    open({ kind: 'movie', key: clip.path, name: 'clip', file: { video: clip } });
    expect(tabs()).toEqual([details, type]);
    cleanup();

    open({ kind: 'show', key: 'kite extras', name: 'Kite Extras', series: kite }, { series: [kite] });
    expect(tabs()).toEqual([details, type]);
  });

  it('opens on the tab that is asked for, and each opening starts there again', async () => {
    const target: EditTarget = { kind: 'movie', key: heat.path, name: 'Heat', file: { video: heat }, tab: 'files' };
    const { user } = open(target, { movies: [heat] });
    expect(screen.getByRole('tab', { name: files }).getAttribute('aria-selected')).toBe('true');
    // The file is listed, and nothing was read for Details
    expect(screen.getByRole('list', { name: strings.versions.files(1) })).toBeTruthy();
    expect(calls.get).not.toHaveBeenCalled();
    await user.click(screen.getByRole('tab', { name: type }));
    expect(kindOf(strings.mark.kinds.movie).getAttribute('aria-checked')).toBe('true');
    await user.click(screen.getByRole('tab', { name: details }));
    expect(await screen.findByLabelText(strings.edit.fields.title)).toBeTruthy();
  });
});

describe('A series’ Type', () => {
  beforeEach(() => {
    for (const call of [calls.get, calls.mark, calls.extra, calls.clipKind, calls.unmark, calls.forget]) call.mockReset();
    calls.get.mockResolvedValue(DETAILS);
    calls.mark.mockResolvedValue(null);
    for (const call of [calls.extra, calls.clipKind, calls.unmark, calls.forget]) call.mockResolvedValue(undefined);
  });

  it('opens on what they are, the episodes of this series, with nothing to save', () => {
    ofSeries(kite);
    expect(screen.getByText(strings.mark.allOf(3))).toBeTruthy();
    expect(kindOf(strings.mark.kindsMany.episode).getAttribute('aria-checked')).toBe('true');
    expect(save()).toHaveProperty('disabled', true);
    expect(screen.queryByRole('button', { name: strings.match.cancel })).toBeNull();
    // Nothing was said of them by the person: nothing to undo
    expect(screen.queryByRole('button', { name: strings.mark.backMany })).toBeNull();
  });

  it('says all its episodes are films of their own', async () => {
    const { user, notify, onClose, onMarked } = ofSeries(kite);
    await user.click(kindOf(strings.mark.kindsMany.movie));
    expect(screen.getByText(strings.mark.filmsHint)).toBeTruthy();
    await user.click(save());
    expect(calls.mark).toHaveBeenCalledWith(ALONE, { kind: 'movie', title: null, year: null, series: null });
    expect(calls.clipKind).not.toHaveBeenCalled();
    expect(notify).toHaveBeenCalledWith(strings.mark.saved, 'success');
    expect(onMarked).toHaveBeenCalledWith(null);
    expect(onClose).toHaveBeenCalled();
  });

  it('says they are clips, of a kind if the person likes', async () => {
    const { user } = ofSeries(kite);
    await user.click(kindOf(strings.mark.kindsMany.clip));
    await user.click(save());
    expect(calls.mark).toHaveBeenCalledWith(ALONE, { kind: 'clip', title: null, year: null, series: null });
    expect(calls.clipKind).toHaveBeenCalledWith(PATHS, null);
  });

  it('moves them to another series with the seasons and numbers they have', async () => {
    calls.mark.mockResolvedValue('dark');
    const { user, onMarked } = ofSeries(kite, { series: [kite, dark] });
    await user.click(screen.getByRole('checkbox', { name: /Dark/ }));
    expect(save()).toHaveProperty('disabled', false);
    await user.click(save());
    expect(calls.mark).toHaveBeenCalledWith(NUMBERED, { kind: 'episode', title: 'Dark', year: null, series: 'dark' });
    expect(onMarked).toHaveBeenCalledWith('dark');
  });

  it('makes them the extras of a film: each leaves the series, then is given the film', async () => {
    const { user } = ofSeries(kite, { movies: [heat] });
    await user.click(kindOf(strings.mark.kindsMany.extra));
    // Nothing to save before the film is picked
    expect(save()).toHaveProperty('disabled', true);
    await user.click(screen.getByRole('checkbox', { name: /Heat/ }));
    await user.click(save());
    expect(calls.mark).toHaveBeenCalledWith(ALONE, { kind: 'clip', title: null, year: null, series: null });
    expect(calls.extra.mock.calls).toEqual(PATHS.map((path) => [path, heat.path]));
  });

  it('undoes what was said of them, and says a failure in the dialog', async () => {
    const said: LibSeries = { ...kite, episodes: [episode(1, { marked: true }), episode(2)] };
    calls.unmark.mockRejectedValueOnce('locked');
    const { user, notify, onClose } = ofSeries(said);
    await user.click(screen.getByRole('button', { name: strings.mark.backMany }));
    expect((await screen.findByRole('alert')).textContent).toBe(strings.match.failed('locked'));
    expect(notify).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    // The next try works: only the file something was said of is let go
    await user.click(screen.getByRole('button', { name: strings.mark.backMany }));
    expect(calls.unmark).toHaveBeenLastCalledWith(said.episodes[0].path);
    expect(calls.forget.mock.calls).toEqual([[said.episodes[0].path]]);
    expect(onClose).toHaveBeenCalled();
  });

  it('is in a dialog that Escape does not close', async () => {
    const { user, onClose } = ofSeries(kite);
    expect(within(screen.getByRole('dialog', { name: strings.edit.title })).getByRole('tabpanel', { name: type })).toBeTruthy();
    await user.keyboard('{Escape}');
    expect(onClose).not.toHaveBeenCalled();
  });
});
