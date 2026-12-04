import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { NotifyContext } from '../shell/notify';
import { strings } from '../strings';
import type { LibPart, LibVersion, LibVideo, Library } from './library';
import { VersionsDialog } from './VersionsDialog';

const calls = vi.hoisted(() => ({ parts: vi.fn(), split: vi.fn(), label: vi.fn(), library: { movies: [] as LibVideo[] } }));
vi.mock('./corrections', async (original) => ({
  ...(await original<typeof import('./corrections')>()),
  partFiles: (paths: string[], parts: boolean) => calls.parts(paths, parts) as Promise<void>,
  splitFiles: (paths: string[], together: boolean, name: string) => calls.split(paths, together, name) as Promise<void>,
  labelVersion: (path: string, text: string) => calls.label(path, text) as Promise<void>,
}));
vi.mock('./library', async (original) => {
  const real = await original<typeof import('./library')>();
  return { ...real, useLibrary: () => ({ ...real.EMPTY_LIBRARY, movies: calls.library.movies }) as Library, usePosters: (hashes: unknown[]) => hashes.map(() => null) };
});

const part = (n: number): LibPart => ({ id: `v${n}`, path: `D:/Films/Stalker CD${n}.avi`, fileName: `Stalker CD${n}.avi`, duration: 4000, size: 700_000_000, missing: false });
const copy = (id: string, fileName: string, more: Partial<LibVersion> = {}): LibVersion => ({ id, path: `D:/Films/${fileName}`, fileName, duration: 8000, width: 1920, height: 1080, size: 9_000_000_000, missing: false, edition: null, ...more });
const film = (more: Partial<LibVideo>): LibVideo => ({ id: 'v1', title: 'Stalker', year: 1979, season: null, episode: null, episodeTitle: null, fileName: 'Stalker CD1.avi', path: 'D:/Films/Stalker CD1.avi', ...more });

/** One copy in two parts. */
const inParts = film({ parts: [part(1), part(2)], duration: 8000 });
/** Two copies in one file each, whose names say nothing. */
const twoFiles = film({ id: 'v5', fileName: 'stalker a.mkv', path: 'D:/Films/stalker a.mkv', versions: [copy('v5', 'stalker a.mkv'), copy('v6', 'stalker b.mkv', { height: 480, width: 640 })] });

function open(video: LibVideo) {
  calls.library.movies = [video];
  const notify = vi.fn();
  render(
    <NotifyContext.Provider value={notify}>
      <VersionsDialog film={video} onClose={vi.fn()} />
    </NotifyContext.Provider>,
  );
  return { user: userEvent.setup(), notify };
}

const rows = () => screen.getAllByRole('listitem');
const tick = (file: string) => screen.getByRole('checkbox', { name: strings.versions.pick(file) });

describe('A film’s files', () => {
  beforeEach(() => {
    for (const call of [calls.parts, calls.split, calls.label]) {
      call.mockReset();
      call.mockResolvedValue(undefined);
    }
  });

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

  it('makes files the parts of one film, in the order they were ticked', async () => {
    const { user, notify } = open(twoFiles);
    // One ticked: nothing about parts yet
    await user.click(tick('stalker b.mkv'));
    expect(screen.queryByRole('button', { name: strings.versions.makeParts })).toBeNull();
    expect(screen.queryByRole('button', { name: strings.versions.notParts })).toBeNull();
    await user.click(tick('stalker a.mkv'));
    // The order shows beside each: b was ticked first
    expect(within(rows()[1]).getByTitle(strings.versions.order(1, 'stalker b.mkv')).textContent).toBe('1');
    expect(within(rows()[0]).getByTitle(strings.versions.order(2, 'stalker a.mkv')).textContent).toBe('2');
    // Every file is ticked: they can't all be moved out, but they can be parts
    expect(screen.getByText(strings.versions.notAll)).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.versions.makeParts }));
    expect(calls.parts).toHaveBeenCalledWith(['D:/Films/stalker b.mkv', 'D:/Films/stalker a.mkv'], true);
    expect(notify).toHaveBeenCalledWith(strings.versions.madeParts(2), 'success');
  });
});
