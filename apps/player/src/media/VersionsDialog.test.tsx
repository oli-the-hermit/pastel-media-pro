import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { NotifyContext } from '../shell/notify';
import { strings } from '../strings';
import type { LibPart, LibSeries, LibVersion, LibVideo, Library } from './library';
import { EditDialog } from './EditDialog';

const calls = vi.hoisted(() => ({
  parts: vi.fn(), split: vi.fn(), label: vi.fn(), join: vi.fn(), move: vi.fn(), remove: vi.fn(), restore: vi.fn(), apart: vi.fn(),
  library: { movies: [] as LibVideo[], series: [] as LibSeries[] },
}));
vi.mock('./corrections', async (original) => ({
  ...(await original<typeof import('./corrections')>()),
  partFiles: (paths: string[], parts: boolean) => calls.parts(paths, parts) as Promise<void>,
  splitFiles: (paths: string[], together: boolean, name: string) => calls.split(paths, together, name) as Promise<void>,
  labelVersion: (path: string, text: string) => calls.label(path, text) as Promise<void>,
  joinFiles: (host: string[], paths: string[]) => calls.join(host, paths) as Promise<void>,
  moveFiles: (paths: string[], host: string[]) => calls.move(paths, host) as Promise<void>,
  removeFiles: (paths: string[]) => calls.remove(paths) as Promise<number>,
  restoreFiles: (paths: string[]) => calls.restore(paths) as Promise<number>,
  episodeApart: (paths: string[], apart: boolean) => calls.apart(paths, apart) as Promise<void>,
}));
vi.mock('./library', async (original) => {
  const real = await original<typeof import('./library')>();
  // One object for one list of films and series, as the real library is: a new one at every render would be a change at every render.
  let read: Library | undefined;
  const library = () =>
    read?.movies === calls.library.movies && read.series === calls.library.series ? read : (read = { ...real.EMPTY_LIBRARY, movies: calls.library.movies, series: calls.library.series });
  return { ...real, useLibrary: library, usePosters: (hashes: unknown[]) => hashes.map(() => null) };
});

const part = (n: number): LibPart => ({ id: `v${n}`, path: `D:/Films/Stalker CD${n}.avi`, fileName: `Stalker CD${n}.avi`, duration: 4000, size: 700_000_000, missing: false });
const copy = (id: string, fileName: string, more: Partial<LibVersion> = {}): LibVersion => ({ id, path: `D:/Films/${fileName}`, fileName, duration: 8000, width: 1920, height: 1080, size: 9_000_000_000, missing: false, edition: null, ...more });
const film = (more: Partial<LibVideo>): LibVideo => ({ id: 'v1', title: 'Stalker', year: 1979, season: null, episode: null, episodeTitle: null, fileName: 'Stalker CD1.avi', path: 'D:/Films/Stalker CD1.avi', ...more });

/** One copy in two parts. */
const inParts = film({ parts: [part(1), part(2)], duration: 8000 });
/** Two copies in one file each, whose names say nothing. */
const twoFiles = film({ id: 'v5', fileName: 'stalker a.mkv', path: 'D:/Films/stalker a.mkv', versions: [copy('v5', 'stalker a.mkv'), copy('v6', 'stalker b.mkv', { height: 480, width: 640 })] });

/** Another film of the library, and one whose two other files are much shorter than it. */
const solaris = film({ id: 'v9', title: 'Solaris', year: 1972, fileName: 'Solaris.mkv', path: 'D:/Films/Solaris.mkv' });
const doubted = film({
  id: 'v5',
  fileName: 'stalker a.mkv',
  path: 'D:/Films/stalker a.mkv',
  versions: [copy('v5', 'stalker a.mkv'), copy('v7', 'Stalker 01.mkv', { duration: 1200, doubt: true }), copy('v8', 'Stalker 02.mkv', { duration: 1200, doubt: true })],
});

function open(video: LibVideo, others: LibVideo[] = []) {
  calls.library.movies = [video, ...others];
  calls.library.series = [];
  const notify = vi.fn();
  const close = vi.fn();
  render(
    <NotifyContext.Provider value={notify}>
      {/* The Files button of a film's page: Edit details, on its Files tab. */}
      <EditDialog target={{ kind: 'movie', key: video.path, name: video.title, file: { video }, tab: 'files' }} onClose={close} />
    </NotifyContext.Provider>,
  );
  return { user: userEvent.setup(), notify, close };
}

const rows = () => screen.getAllByRole('listitem');
const tick = (file: string) => screen.getByRole('checkbox', { name: strings.versions.pick(file) });
/** Opens a copy's own menu and picks one thing in it. */
async function choose(user: ReturnType<typeof userEvent.setup>, file: string, item: string) {
  await user.click(screen.getByRole('button', { name: strings.versions.menuOf(file) }));
  await user.click(screen.getByRole('menuitem', { name: item }));
}

beforeEach(() => {
  for (const call of [calls.parts, calls.split, calls.label, calls.join, calls.move, calls.remove, calls.restore, calls.apart]) {
    call.mockReset();
    call.mockResolvedValue(undefined);
  }
  calls.remove.mockResolvedValue(1);
  calls.restore.mockResolvedValue(1);
});

describe('A film’s files', () => {

  it('lists the parts of a copy together, each with its number', () => {
    open(inParts);
    expect(rows().map((r) => within(r).getByText(/^Stalker CD\d\.avi$/).textContent)).toEqual(['Stalker CD1.avi', 'Stalker CD2.avi']);
    expect(within(rows()[0]).getByText(new RegExp(`^${strings.versions.part(1)}`))).toBeTruthy();
    expect(within(rows()[1]).getByText(new RegExp(`^${strings.versions.part(2)}`))).toBeTruthy();
    // One copy: nothing to name
    expect(screen.queryByRole('textbox', { name: strings.versions.nameOf('Stalker CD1.avi') })).toBeNull();
  });

  it('says files are no parts, whatever their names say', async () => {
    const { user, notify } = open(inParts);
    await user.click(tick('Stalker CD2.avi'));
    expect(screen.queryByRole('button', { name: strings.versions.makeParts })).toBeNull();
    await user.click(screen.getByRole('button', { name: strings.versions.notParts }));
    expect(calls.parts).toHaveBeenCalledWith(['D:/Films/Stalker CD2.avi'], false);
    expect(notify).toHaveBeenCalledWith(strings.versions.undidParts, 'success');
  });

  it('says what could not be done in the dialog, until the next try', async () => {
    const { user, notify, close } = open(inParts);
    await user.click(tick('Stalker CD2.avi'));
    calls.parts.mockRejectedValueOnce('locked');
    await user.click(screen.getByRole('button', { name: strings.versions.notParts }));
    expect((await screen.findByRole('alert')).textContent).toBe(strings.match.failed('locked'));
    expect(notify).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: strings.versions.notParts }));
    expect(notify).toHaveBeenCalledWith(strings.versions.undidParts, 'success');
    expect(screen.queryByRole('alert')).toBeNull();
    // Each change is kept at once: the dialog ends with Done
    await user.click(screen.getByRole('button', { name: strings.organise.done }));
    expect(close).toHaveBeenCalled();
  });

  it('makes files the parts of one film, in the order they were ticked', async () => {
    const { user, notify } = open(twoFiles);
    // One ticked: nothing about parts yet
    await user.click(tick('stalker b.mkv'));
    expect(screen.queryByRole('button', { name: strings.versions.makeParts })).toBeNull();
    expect(screen.queryByRole('button', { name: strings.versions.notParts })).toBeNull();
    await user.click(tick('stalker a.mkv'));
    // The order shows beside each: b was ticked first
    expect(within(rows()[1]).getByLabelText(strings.versions.order(1, 'stalker b.mkv')).textContent).toBe('1');
    expect(within(rows()[0]).getByLabelText(strings.versions.order(2, 'stalker a.mkv')).textContent).toBe('2');
    // Every file is ticked: they can't all be moved out, but they can be parts
    expect(screen.getByText(strings.versions.notAll)).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.versions.makeParts }));
    expect(calls.parts).toHaveBeenCalledWith(['D:/Films/stalker b.mkv', 'D:/Films/stalker a.mkv'], true);
    expect(notify).toHaveBeenCalledWith(strings.versions.madeParts(2), 'success');
  });

  it('names each version in a field that says what it is', async () => {
    const { user } = open(twoFiles);
    expect(screen.getAllByText(strings.versions.nameLabel)).toHaveLength(2);
    await user.type(screen.getByRole('textbox', { name: strings.versions.nameOf('stalker b.mkv') }), 'The small one{Enter}');
    expect(calls.label).toHaveBeenCalledWith('D:/Films/stalker b.mkv', 'The small one');
  });

  it('moves a copy to another film in one step, from the copy’s own menu', async () => {
    const { user, notify, close } = open(twoFiles, [solaris]);
    await choose(user, 'stalker b.mkv', strings.versions.moveTo);
    const dialog = screen.getByRole('dialog', { name: strings.versions.moveTitle });
    // Its own film is not offered
    expect(within(dialog).getAllByRole('checkbox')).toHaveLength(1);
    expect(within(dialog).getByRole<HTMLButtonElement>('button', { name: strings.versions.moveGo }).disabled).toBe(true);
    // Nothing picked yet: nothing to cancel
    expect(within(dialog).queryByRole('button', { name: strings.match.cancel })).toBeNull();
    await user.click(within(dialog).getByRole('checkbox', { name: /Solaris/ }));
    expect(within(dialog).getByRole('button', { name: strings.match.cancel })).toBeTruthy();
    await user.click(within(dialog).getByRole('button', { name: strings.versions.moveGo }));
    expect(calls.move).toHaveBeenCalledWith(['D:/Films/stalker b.mkv'], ['D:/Films/Solaris.mkv']);
    expect(notify).toHaveBeenCalledWith(strings.versions.movedTo('Solaris'), 'success');
    // The film still has a file: its files stay open
    expect(close).not.toHaveBeenCalled();
  });

  it('makes a copy a title of its own, which the only copy already is', async () => {
    const { user } = open(twoFiles);
    await choose(user, 'stalker b.mkv', strings.versions.own);
    expect(calls.split).toHaveBeenCalledWith(['D:/Films/stalker b.mkv'], true, '');
  });

  it('offers the same for a film with one file, but not a title of its own', async () => {
    const { user } = open(inParts);
    await user.click(screen.getByRole('button', { name: strings.versions.menuOf('Stalker CD1.avi') }));
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual([strings.versions.moveTo, strings.versions.episode, strings.versions.remove]);
    // One menu for the copy, not one for each of its parts
    expect(screen.queryByRole('button', { name: strings.versions.menuOf('Stalker CD2.avi') })).toBeNull();
  });

  it('removes a copy from the library, with every part of it, and the toast undoes it', async () => {
    const { user, notify, close } = open(inParts);
    await choose(user, 'Stalker CD1.avi', strings.versions.remove);
    const both = ['D:/Films/Stalker CD1.avi', 'D:/Films/Stalker CD2.avi'];
    expect(calls.remove).toHaveBeenCalledWith(both);
    const [said, tone, options] = notify.mock.calls.at(-1) as [string, string, { action: { label: string; onClick: () => void } }];
    expect([said, tone, options.action.label]).toEqual([strings.removed.done('Stalker CD1.avi'), 'success', strings.removed.undo]);
    // Nothing of the film is left: its files close
    expect(close).toHaveBeenCalled();
    options.action.onClick();
    expect(calls.restore).toHaveBeenCalledWith(both);
  });

  it('says which files are much shorter than the film, and what can be done about them', async () => {
    const { user, notify } = open(doubted);
    const note = screen.getByRole('note');
    expect(within(note).getByText(strings.doubt.note(2))).toBeTruthy();
    expect(rows().map((r) => within(r).queryByText(new RegExp(strings.doubt.short)) !== null)).toEqual([false, true, true]);
    const short = ['D:/Films/Stalker 01.mkv', 'D:/Films/Stalker 02.mkv'];
    await user.click(within(note).getByRole('button', { name: strings.doubt.apart }));
    expect(calls.split).toHaveBeenCalledWith(short, false, '');
    expect(notify).toHaveBeenCalledWith(strings.doubt.apartDone(2), 'success');
    // The person's word: they are put with the film's file that is in no doubt
    await user.click(within(note).getByRole('button', { name: strings.doubt.keep(2) }));
    expect(calls.join).toHaveBeenCalledWith(['D:/Films/stalker a.mkv'], short);
    // As episodes: What is this? opens on the first of them, on Episode, with the other ticked
    await user.click(within(note).getByRole('button', { name: strings.doubt.episodes(2) }));
    const mark = screen.getByRole('dialog', { name: strings.mark.title });
    expect(within(mark).getByRole('radio', { name: strings.mark.kinds.episode }).getAttribute('aria-checked')).toBe('true');
    expect(within(mark).getByText('Stalker 01.mkv')).toBeTruthy();
    expect(within(mark).getByText('Stalker 02.mkv')).toBeTruthy();
  });
});

/** An episode of a series, in the folder of its show. */
const episode = (id: string, n: number, fileName: string, more: Partial<LibVideo> = {}): LibVideo => ({
  id, title: 'Dark', year: null, season: 1, episode: n, episodeTitle: null, fileName, path: `D:/TV/Dark/${fileName}`, ...more,
});
const show = (file: string) => ({ path: `D:/TV/Dark/${file}` });
/** The first episode in two copies, the second in one; and the first with one of its copies listed on its own. */
const twice = episode('v20', 1, 'Dark.S01E01.2160p.mkv', {
  versions: [copy('v20', 'Dark.S01E01.2160p.mkv', show('Dark.S01E01.2160p.mkv')), copy('v21', 'Dark.S01E01.720p.mkv', { ...show('Dark.S01E01.720p.mkv'), height: 720, width: 1280 })],
});
const dark = (episodes: LibVideo[]): LibSeries => ({ id: 's0', key: 'dark', title: 'Dark', episodes });

function openEpisode(of: LibVideo, series: LibSeries, films: LibVideo[] = []) {
  calls.library.movies = films;
  calls.library.series = [series];
  const notify = vi.fn();
  const close = vi.fn();
  render(
    <NotifyContext.Provider value={notify}>
      <EditDialog target={{ kind: 'episode', key: of.path, name: of.fileName, file: { video: of, series }, tab: 'files' }} onClose={close} />
    </NotifyContext.Provider>,
  );
  return { user: userEvent.setup(), notify, close };
}

describe('An episode’s files', () => {
  it('lists its copies, each with a name to give and what can be done with it', async () => {
    const { user } = openEpisode(twice, dark([twice, episode('v22', 2, 'Dark.S01E02.mkv')]));
    expect(screen.getByText(strings.versions.hintEpisode)).toBeTruthy();
    expect(rows().map((r) => r.querySelector('.mp-file-name')?.textContent)).toEqual(['Dark.S01E01.2160p.mkv', 'Dark.S01E01.720p.mkv']);
    expect(screen.getAllByLabelText(strings.versions.nameLabel)).toHaveLength(2);
    await user.click(screen.getByRole('button', { name: strings.versions.menuOf('Dark.S01E01.720p.mkv') }));
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual([strings.versions.moveTo, strings.versions.what, strings.versions.apart, strings.versions.remove]);
    // Nothing of a film's: no other film's files to put with it
    expect(screen.queryByText(strings.versions.join)).toBeNull();
  });

  it('lists a copy on its own, and the toast puts it back', async () => {
    const { user, notify, close } = openEpisode(twice, dark([twice]));
    await choose(user, 'Dark.S01E01.720p.mkv', strings.versions.apart);
    expect(calls.apart).toHaveBeenCalledWith(['D:/TV/Dark/Dark.S01E01.720p.mkv'], true);
    const [said, tone, options] = notify.mock.calls.at(-1) as [string, string, { action: { label: string; onClick: () => void } }];
    expect([said, tone, options.action.label]).toEqual([strings.versions.apartDone('Dark.S01E01.720p.mkv'), 'success', strings.removed.undo]);
    expect(close).not.toHaveBeenCalled();
    options.action.onClick();
    expect(calls.apart).toHaveBeenLastCalledWith(['D:/TV/Dark/Dark.S01E01.720p.mkv'], false);
  });

  it('says when a copy is listed on its own, and puts them together again', async () => {
    const large = episode('v20', 1, 'Dark.S01E01.2160p.mkv');
    const small = episode('v21', 1, 'Dark.S01E01.720p.mkv');
    const { user, notify } = openEpisode(large, dark([large, small, episode('v22', 2, 'Dark.S01E02.mkv')]));
    expect(screen.getByText(strings.versions.hintEpisodeOne)).toBeTruthy();
    expect(screen.getByText(strings.versions.others(1))).toBeTruthy();
    // The only copy here is an entry of its own already
    await user.click(screen.getByRole('button', { name: strings.versions.menuOf('Dark.S01E01.2160p.mkv') }));
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual([strings.versions.moveTo, strings.versions.what, strings.versions.remove]);
    await user.keyboard('{Escape}');
    await user.click(screen.getByRole('button', { name: strings.versions.rejoin }));
    expect(calls.apart).toHaveBeenCalledWith(['D:/TV/Dark/Dark.S01E01.2160p.mkv', 'D:/TV/Dark/Dark.S01E01.720p.mkv'], false);
    expect(notify).toHaveBeenCalledWith(strings.versions.rejoined, 'success');
  });

  it('moves a copy to a film, and offers the series too', async () => {
    const { user } = openEpisode(twice, dark([twice]), [solaris]);
    await choose(user, 'Dark.S01E01.720p.mkv', strings.versions.moveTo);
    const dialog = screen.getByRole('dialog', { name: strings.versions.moveTitle });
    expect(within(dialog).getAllByRole('checkbox')).toHaveLength(2);
    await user.click(within(dialog).getByRole('checkbox', { name: /Solaris/ }));
    await user.click(within(dialog).getByRole('button', { name: strings.versions.moveGo }));
    expect(calls.move).toHaveBeenCalledWith(['D:/TV/Dark/Dark.S01E01.720p.mkv'], ['D:/Films/Solaris.mkv']);
  });

  it('says files are the parts of one copy', async () => {
    const { user, notify } = openEpisode(twice, dark([twice]));
    await user.click(tick('Dark.S01E01.720p.mkv'));
    // One ticked file that is no part: nothing to do with it here
    expect(screen.queryByRole('button', { name: strings.versions.makePartsEpisode })).toBeNull();
    await user.click(tick('Dark.S01E01.2160p.mkv'));
    await user.click(screen.getByRole('button', { name: strings.versions.makePartsEpisode }));
    expect(calls.parts).toHaveBeenCalledWith(['D:/TV/Dark/Dark.S01E01.720p.mkv', 'D:/TV/Dark/Dark.S01E01.2160p.mkv'], true);
    expect(notify).toHaveBeenCalledWith(strings.versions.madePartsEpisode(2), 'success');
  });
});
