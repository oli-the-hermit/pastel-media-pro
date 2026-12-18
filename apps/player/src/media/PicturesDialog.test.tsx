import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { NotifyContext } from '../shell/notify';
import { strings } from '../strings';
import type { EditTarget } from './EditDialog';
import type { Made, PictureState } from './pictures';
import { frameMoments } from './pictures';
import { PicturesDialog } from './PicturesDialog';

const calls = vi.hoisted(() => ({ get: vi.fn(), frames: vi.fn(), open: vi.fn(), pick: vi.fn(), preview: vi.fn() }));
vi.mock('./pictures', async (original) => ({
  ...(await original<typeof import('./pictures')>()),
  picturesGet: calls.get,
  pictureFrames: calls.frames,
  pictureOpen: calls.open,
  picturePick: calls.pick,
  previewOf: calls.preview,
}));

const picture = (role: PictureState['role'], more: Partial<PictureState> = {}): PictureState => ({
  role, current: `${role}-now`, automatic: `${role}-now`, own: false, source: null, tone: null, automaticTone: null, tmdb: [], chosen: null, frames: role !== 'logo', made: false, ...more,
});
const offered = (path: string, lang: string | null = 'en') => ({ path, lang, width: 2000, height: 3000 });

const FILM: PictureState[] = [
  picture('poster', { tmdb: [offered('/usual.jpg'), offered('/other.jpg', null), offered('/third.jpg')], chosen: '/usual.jpg' }),
  picture('backdrop', { own: true, source: 'frame:35', current: 'my-frame', automatic: 'tmdbs-backdrop', tmdb: [offered('/b.jpg', null)], chosen: '/b.jpg' }),
  picture('logo', { current: null, automatic: null, tmdb: [offered('/logo.svg')] }),
];
const heat: EditTarget = { kind: 'movie', key: 'D:\\Films\\Heat.mkv', name: 'Heat' };
const made = (hash: string, at: number | null): Made => ({ hash, width: 1280, height: 720, at, tone: null });

function open(target: EditTarget, state: PictureState[], only?: PictureState['role']) {
  calls.get.mockResolvedValue(state);
  calls.pick.mockResolvedValue(undefined);
  calls.preview.mockImplementation((_role: string, path: string) => Promise.resolve({ url: `data:${path}`, tone: path.includes('logo') ? 'light' : null }));
  const notify = vi.fn();
  const onClose = vi.fn();
  render(
    <NotifyContext.Provider value={notify}>
      <PicturesDialog target={target} only={only} onClose={onClose} />
    </NotifyContext.Provider>,
  );
  return { user: userEvent.setup(), notify, onClose };
}

const tiles = () => screen.getAllByRole('radio').filter((r) => r.className.includes('ps-picture-option')).map((r) => r.getAttribute('aria-label'));
const tile = (name: string | RegExp) => screen.getByRole('radio', { name });
const save = () => screen.getByRole('button', { name: strings.pictures.save });
const role = (name: string) => screen.getByRole('radio', { name });

describe('Choose pictures', () => {
  beforeEach(() => Object.values(calls).forEach((c) => c.mockReset()));

  it('offers one picture only when asked for one (a clip’s, from its tile)', async () => {
    open(heat, FILM, 'backdrop');
    await screen.findByRole('radio', { name: strings.pictures.shownNow });
    expect(screen.getByRole('dialog', { name: strings.pictures.titleOne })).toBeTruthy();
    // No choice between poster, backdrop and logo: the tiles are the backdrop's
    expect(screen.queryByRole('radio', { name: strings.pictures.roles.poster })).toBeNull();
    expect(screen.getByRole('radiogroup', { name: strings.pictures.roles.backdrop })).toBeTruthy();
    expect(tiles()).toContain(strings.pictures.theAutomatic);
  });

  it('offers them all when the one asked for is not among them', async () => {
    open(heat, FILM, 'still');
    await screen.findByRole('radio', { name: strings.pictures.shownNow });
    expect(screen.getByRole('radio', { name: strings.pictures.roles.poster })).toBeTruthy();
  });

  it('offers the one shown now, then TMDB’s others, with the automatic one only once', async () => {
    open(heat, FILM);
    const now = await screen.findByRole('radio', { name: strings.pictures.shownNow });
    expect(calls.get).toHaveBeenCalledWith({ kind: 'movie', key: heat.key });
    expect(now.getAttribute('aria-checked')).toBe('true');
    // The usual poster is the one shown: it is not listed again among TMDB's
    expect(tiles()).toEqual([strings.pictures.shownNow, strings.pictures.tmdbLabel(strings.pictures.noWords, 2000, 3000), strings.pictures.tmdbLabel('EN', 2000, 3000)]);
    expect(calls.preview.mock.calls.map((c) => c[1])).toEqual(['/usual.jpg', '/other.jpg', '/third.jpg']);
    expect(save()).toHaveProperty('disabled', true);
    expect(screen.getByRole('button', { name: strings.pictures.choose })).toBeTruthy();
  });

  it('picks one of TMDB’s for the poster and goes back to the automatic backdrop, in one save', async () => {
    const { user, notify, onClose } = open(heat, FILM);
    await screen.findByRole('radio', { name: strings.pictures.shownNow });
    await user.click(tile(strings.pictures.tmdbLabel(strings.pictures.noWords, 2000, 3000)));
    await user.click(role(strings.pictures.roles.backdrop));
    // A backdrop of the person's own: the automatic one is offered beside it, and is TMDB's usual one
    expect(tiles()).toEqual([strings.pictures.shownNow, strings.pictures.theAutomatic]);
    await user.click(tile(strings.pictures.theAutomatic));
    await user.click(save());
    expect(calls.pick.mock.calls).toEqual([
      [{ kind: 'movie', key: heat.key }, 'poster', { from: 'tmdb', path: '/other.jpg' }],
      [{ kind: 'movie', key: heat.key }, 'backdrop', { from: 'automatic' }],
    ]);
    expect(notify).toHaveBeenCalledWith(strings.pictures.saved, 'success');
    expect(onClose).toHaveBeenCalled();
  });

  it('makes frames of the video to choose from, more each time, and none for a logo', async () => {
    const { user } = open(heat, FILM);
    await screen.findByRole('radio', { name: strings.pictures.shownNow });
    calls.frames.mockResolvedValueOnce([made('f1', 20), made('f2', 40)]).mockResolvedValueOnce([made('f3', 10)]);
    await user.click(screen.getByRole('button', { name: strings.pictures.frames }));
    expect(calls.frames).toHaveBeenLastCalledWith({ kind: 'movie', key: heat.key }, 'poster', frameMoments(0));
    expect(tiles().slice(-2)).toEqual([strings.pictures.frameAt(20), strings.pictures.frameAt(40)]);
    await user.click(screen.getByRole('button', { name: strings.pictures.moreFrames }));
    expect(calls.frames).toHaveBeenLastCalledWith(expect.anything(), 'poster', frameMoments(1));
    await user.click(tile(strings.pictures.frameAt(10)));
    await user.click(save());
    expect(calls.pick).toHaveBeenCalledWith({ kind: 'movie', key: heat.key }, 'poster', { from: 'made', hash: 'f3' });
    // A logo is not a frame; one that TMDB lists and was not fetched yet is among its others
    await user.click(role(strings.pictures.roles.logo));
    expect(screen.queryByRole('button', { name: strings.pictures.frames })).toBeNull();
    expect(tiles()).toEqual([strings.pictures.tmdbLabel('EN', 2000, 3000)]);
    expect(tile(strings.pictures.tmdbLabel('EN', 2000, 3000)).className).toContain('is-on-dark');
  });

  it('makes the first frames by itself where the picture is one the app took from the video, or there is none', async () => {
    calls.frames.mockImplementation((_what: unknown, of: string) => Promise.resolve(of === 'poster' ? [made('p1', 20), made('p2', 40), made('p1', 60)] : [made('b1', 20)]));
    const { user } = open(heat, [picture('poster', { current: null, automatic: null }), picture('backdrop', { made: true }), picture('logo', { current: null, automatic: null })]);
    // No poster at all: frames in a poster's shape come in without a click, and the button is for more. A still
    // scene gives the same picture at two moments: that is one tile
    await screen.findByRole('radio', { name: strings.pictures.frameAt(20) });
    expect(calls.frames).toHaveBeenCalledTimes(1);
    expect(calls.frames).toHaveBeenLastCalledWith({ kind: 'movie', key: heat.key }, 'poster', frameMoments(0));
    expect(tiles()).toEqual([strings.pictures.frameAt(20), strings.pictures.frameAt(40)]);
    expect(screen.getByRole('button', { name: strings.pictures.moreFrames })).toBeTruthy();
    // A backdrop the app took by itself: the same, beside the one shown now; once, not again when it is opened again
    await user.click(role(strings.pictures.roles.backdrop));
    await screen.findByRole('radio', { name: strings.pictures.frameAt(20) });
    expect(calls.frames).toHaveBeenLastCalledWith(expect.anything(), 'backdrop', frameMoments(0));
    expect(tiles()).toEqual([strings.pictures.shownNow, strings.pictures.frameAt(20)]);
    await user.click(role(strings.pictures.roles.logo));
    await user.click(role(strings.pictures.roles.backdrop));
    await user.click(role(strings.pictures.roles.poster));
    expect(calls.frames).toHaveBeenCalledTimes(2);
    // Nothing is replaced before Save
    expect(calls.pick).not.toHaveBeenCalled();
  });

  it('takes an image of the person’s own, chosen at once, and says why one is refused', async () => {
    const { user, notify, onClose } = open({ kind: 'episode', key: 'D:\\Dark\\Dark.S01E01.mkv', name: '1. Secrets' }, [picture('still')]);
    await screen.findByRole('radio', { name: strings.pictures.shownNow });
    // An episode has one picture: nothing to choose between
    expect(screen.queryByRole('radiogroup', { name: strings.pictures.role })).toBeNull();
    calls.open.mockResolvedValueOnce(made('mine', null)).mockRejectedValueOnce('too-large').mockResolvedValueOnce(null);
    await user.click(screen.getByRole('button', { name: strings.pictures.choose }));
    expect(calls.open).toHaveBeenCalledWith('still');
    expect(tile(strings.pictures.yours).getAttribute('aria-checked')).toBe('true');
    await user.click(screen.getByRole('button', { name: strings.pictures.choose }));
    // Said in the dialog, above its buttons: not a toast
    expect((await screen.findByRole('alert')).textContent).toBe(strings.pictures.tooLarge);
    expect(notify).not.toHaveBeenCalled();
    // Cancelled in Windows' dialog: nothing changes, and the next try clears what was said
    await user.click(screen.getByRole('button', { name: strings.pictures.choose }));
    expect(tiles()).toEqual([strings.pictures.shownNow, strings.pictures.yours]);
    expect(screen.queryByRole('alert')).toBeNull();
    calls.pick.mockRejectedValueOnce('picture-gone');
    await user.click(save());
    expect(calls.pick).toHaveBeenCalledWith({ kind: 'episode', key: 'D:\\Dark\\Dark.S01E01.mkv' }, 'still', { from: 'made', hash: 'mine' });
    // A save that failed leaves the dialog open and says why
    expect((await screen.findByRole('alert')).textContent).toBe(strings.pictures.gone);
    expect(notify).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('says so when the pictures can’t be read', async () => {
    calls.get.mockRejectedValue('gone');
    render(<PicturesDialog target={heat} onClose={() => {}} />);
    expect(await screen.findByText(strings.pictures.failed)).toBeTruthy();
  });
});

it('asks for frames at other moments each time', () => {
  expect(frameMoments(0)).toEqual([20, 40, 60, 80]);
  expect(frameMoments(1)).toEqual([10, 30, 50, 70]);
  const seen = new Set([0, 1, 2, 3, 4, 5, 6, 7].flatMap(frameMoments));
  expect(seen.size).toBe(32);
});
