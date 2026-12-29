import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Job } from '../media/import/api';
import { EMPTY_LIBRARY } from '../media/library';
import { strings } from '../strings';
import { Notifications } from './Notifications';
import { NotifyContext } from './notify';

const app = vi.hoisted(() => ({ jobs: [] as unknown[], online: null as unknown, places: [] as unknown[], clear: vi.fn(() => Promise.resolve()), asked: vi.fn() }));
vi.mock('../media/import/api', async (load) => ({ ...(await load<object>()), useJobs: () => app.jobs, clearFinished: app.clear }));
vi.mock('../media/online', async (load) => ({ ...(await load<object>()), useOnline: () => app.online, refreshOnline: app.asked }));
vi.mock('../media/LibraryFolders', () => ({ usePlaces: () => [app.places, () => {}] }));
vi.mock('../media/LookDialog', () => ({ LookDialog: ({ open, kind }: { open: boolean; kind: string }) => (open ? <p>{`Looking at ${kind}`}</p> : null) }));

const words = strings.notifications;
const job = (more: Partial<Job>) =>
  ({ id: 1, kind: 'import', place: 'D:/Films', state: 'running', total: 40, done: 12, added: 12, updated: 0, missing: 0, doneBytes: 300, totalBytes: 1000, current: 'Heat.mkv', errors: [], ...more }) as Job;

const bell = (n: number) => screen.getByRole('button', { name: words.open(n) });
const panel = () => within(screen.getByRole('dialog', { name: words.title }));

function show(library = EMPTY_LIBRARY as typeof EMPTY_LIBRARY | null) {
  const notify = vi.fn();
  const onReviewFiles = vi.fn();
  const of = () => (
    <NotifyContext.Provider value={notify}>
      <Notifications library={library} onReviewFiles={onReviewFiles} />
    </NotifyContext.Provider>
  );
  const view = render(of());
  return { user: userEvent.setup(), notify, onReviewFiles, again: () => view.rerender(of()) };
}

afterEach(() => {
  Object.assign(app, { jobs: [], online: null, places: [] });
  app.clear.mockClear();
  app.asked.mockClear();
});

describe('Notifications', () => {
  it('says so when nothing waits, with no number on the bell; Esc gives the focus back to it', async () => {
    const { user } = show();
    expect(bell(0).querySelector('.ps-icon-button-badge')).toBeNull();
    await user.click(bell(0));
    expect(panel().getByText(words.none)).toBeTruthy();
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(bell(0));
  });

  it('counts the work under way and what waits for the person, and opens each where it is settled', async () => {
    app.jobs = [job({}), job({ id: 2, place: 'D:/Clips', state: 'done', done: 40, current: null })];
    app.online = { tmdbKey: true, look: 21, music: { on: true, look: 3, artistLook: 2 } };
    app.places = [{ id: 1, path: 'D:/Films', found: true, missing: 4 }, { id: 2, path: 'E:/Old', found: false, missing: 90 }];
    const { user, onReviewFiles } = show();
    // One for the work; titles, albums, artists, a folder and files: five. What is done is not counted, nor each title.
    await user.click(bell(6));
    expect(panel().getByRole('region', { name: words.going }).textContent).toContain('Films');
    expect(panel().getByRole('region', { name: words.finished }).textContent).toContain('Clips');
    for (const text of [strings.look.open(21), strings.album.look.open(3), strings.artist.look.open(2), words.folders(1), words.missing(4)]) expect(panel().getByText(text)).toBeTruthy();

    await user.click(panel().getByRole('button', { name: words.clearFinished }));
    expect(app.clear).toHaveBeenCalledTimes(1);
    await user.click(panel().getByRole('button', { name: `${words.review}: ${words.missing(4)}` }));
    expect(onReviewFiles).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('dialog')).toBeNull();
    await user.click(bell(6));
    await user.click(panel().getByRole('button', { name: `${words.review}: ${strings.album.look.open(3)}` }));
    expect(screen.getByText('Looking at albums')).toBeTruthy();
  });

  it('keeps work that failed among what waits, and tells when work starts and ends', () => {
    const { notify, again } = show();
    app.jobs = [job({})];
    again();
    expect(notify).toHaveBeenLastCalledWith(words.started('Adding Films'), 'info');
    app.jobs = [job({ state: 'failed' })];
    again();
    expect(notify).toHaveBeenCalledTimes(2);
    expect(notify.mock.lastCall?.[1]).toBe('error');
    expect(bell(1)).toBeTruthy();
  });

  it('asks nothing of the library until a page has read it', () => {
    show(null);
    expect(app.asked).not.toHaveBeenCalled();
  });
});
