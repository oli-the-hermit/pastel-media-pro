import { renderHook } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PAD_SEEK_S, padRoot, runIntent, suspendPad, usePadInput, type PadActions } from './input';

const bigPicture = vi.hoisted(() => ({ on: false }));
vi.mock('./bigPicture', () => ({ isBigPicture: () => bigPicture.on }));

afterEach(() => {
  bigPicture.on = false;
  document.body.innerHTML = '';
  document.documentElement.removeAttribute('data-ps-input');
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const actions = (over: Partial<PadActions> = {}): PadActions => ({
  playing: true,
  watching: false,
  toggle: vi.fn(),
  skip: vi.fn(),
  next: vi.fn(),
  previous: vi.fn(),
  section: vi.fn(),
  ...over,
});

const page = (html: string) => {
  document.body.innerHTML = `<section data-mp-page="active">${html}</section>`;
};

/** jsdom lays nothing out: says where an element is, so that the arrows can stop on it. */
const place = (el: Element, top: number) => {
  el.getBoundingClientRect = () => ({ left: 0, right: 400, top, bottom: top + 40, width: 400, height: 40, x: 0, y: top, toJSON: () => ({}) });
  return el as HTMLElement;
};

describe('padRoot', () => {
  const shell = (pageHtml: string) => {
    document.body.innerHTML = `<div data-mp-shell><nav><button id="back">Back</button></nav><main><section data-mp-page="active">${pageHtml}</section></main></div>`;
    place(document.getElementById('back')!, 0);
    return { shell: document.querySelector('[data-mp-shell]'), page: document.querySelector('[data-mp-page]') };
  };

  it('is the page that shows in the normal window', () => {
    const { page } = shell('<button id="tile">Heat</button>');
    expect(padRoot()).toBe(page);
  });

  it('is the whole window in Big Picture, and the page for a first press with the focus nowhere', () => {
    bigPicture.on = true;
    const parts = shell('<button id="tile">Heat</button>');
    const tile = place(document.getElementById('tile')!, 100);
    // Nothing has the focus: the first press goes to the page, not to the bar over it.
    expect(padRoot()).toBe(parts.page);
    tile.focus();
    expect(padRoot()).toBe(parts.shell);
    document.getElementById('back')!.focus();
    expect(padRoot()).toBe(parts.shell);
  });

  it('is the whole window for a page with nothing to stop on, and the page alone for a video', () => {
    bigPicture.on = true;
    const empty = shell('<p>Nothing is playing.</p>');
    expect(padRoot()).toBe(empty.shell);
    const watching = shell('<div class="mp-video"><button id="play">Play</button></div>');
    place(document.getElementById('play')!, 100).focus();
    expect(padRoot()).toBe(watching.page);
  });

  it('walks from a page up to the bar with a D-pad in Big Picture', () => {
    bigPicture.on = true;
    shell('<button id="tile">Heat</button>');
    place(document.getElementById('tile')!, 100).focus();
    // No page of React's here to move the focus for the key: the intent does it, in the whole window.
    expect(runIntent('up', actions())).toBe(true);
    expect(document.activeElement).toBe(document.getElementById('back'));
  });
});

describe('runIntent', () => {
  it('presses what has the focus with A, and plays or pauses with the focus nowhere', () => {
    page('<button id="open">Open</button>');
    const open = document.getElementById('open')!;
    const clicked = vi.fn();
    open.addEventListener('click', clicked);
    const app = actions();
    expect(runIntent('accept', app)).toBe(true);
    expect(app.toggle).toHaveBeenCalledTimes(1);
    open.focus();
    expect(runIntent('accept', app)).toBe(true);
    expect(clicked).toHaveBeenCalledTimes(1);
    expect(app.toggle).toHaveBeenCalledTimes(1);
    // Nothing plays and nothing has the focus: nothing to do.
    open.blur();
    expect(runIntent('accept', actions({ playing: false }))).toBe(false);
  });

  it('plays or pauses with A on a video itself, and not on something else that Enter does not press', () => {
    page('<div id="video" tabindex="0">Heat</div>');
    document.getElementById('video')!.focus();
    const listening = actions();
    expect(runIntent('accept', listening)).toBe(false);
    expect(listening.toggle).not.toHaveBeenCalled();
    const watching = actions({ watching: true });
    expect(runIntent('accept', watching)).toBe(true);
    expect(watching.toggle).toHaveBeenCalledTimes(1);
  });

  it('plays the tile in focus with X, else plays or pauses', () => {
    page('<span data-ps-intent-scope><button id="tile">Heat</button><span data-ps-intent="play"><button id="play">Play Heat</button></span></span><button id="other">Other</button>');
    const played = vi.fn();
    document.getElementById('play')!.addEventListener('click', played);
    const app = actions();
    document.getElementById('tile')!.focus();
    expect(runIntent('play', app)).toBe(true);
    expect(played).toHaveBeenCalledTimes(1);
    expect(app.toggle).not.toHaveBeenCalled();
    document.getElementById('other')!.focus();
    expect(runIntent('play', app)).toBe(true);
    expect(app.toggle).toHaveBeenCalledTimes(1);
    expect(runIntent('play', actions({ playing: false }))).toBe(false);
  });

  it('seeks with the triggers and plays or pauses with a play key, only while something plays', () => {
    const app = actions();
    expect(runIntent('seekBack', app)).toBe(true);
    expect(runIntent('seekForward', app)).toBe(true);
    expect(app.skip).toHaveBeenNthCalledWith(1, -PAD_SEEK_S);
    expect(app.skip).toHaveBeenNthCalledWith(2, PAD_SEEK_S);
    expect(runIntent('playPause', app)).toBe(true);
    expect(runIntent('next', app)).toBe(true);
    expect(runIntent('previous', app)).toBe(true);
    expect(app.toggle).toHaveBeenCalledTimes(1);
    expect(app.next).toHaveBeenCalledTimes(1);
    expect(app.previous).toHaveBeenCalledTimes(1);
    const idle = actions({ playing: false });
    for (const intent of ['seekBack', 'seekForward', 'playPause', 'next', 'previous'] as const) expect(runIntent(intent, idle)).toBe(false);
    expect(idle.skip).not.toHaveBeenCalled();
  });

  it('changes section with the shoulders; in a video they are the one before and after', () => {
    const app = actions();
    expect(runIntent('sectionNext', app)).toBe(true);
    expect(runIntent('sectionPrevious', app)).toBe(true);
    expect(app.section).toHaveBeenNthCalledWith(1, 1);
    expect(app.section).toHaveBeenNthCalledWith(2, -1);
    const watching = actions({ watching: true });
    expect(runIntent('sectionNext', watching)).toBe(true);
    expect(runIntent('sectionPrevious', watching)).toBe(true);
    expect(watching.section).not.toHaveBeenCalled();
    expect(watching.next).toHaveBeenCalledTimes(1);
    expect(watching.previous).toHaveBeenCalledTimes(1);
  });

  it('moves in the page that shows, and goes back as Esc does', () => {
    page('<button id="one">One</button>');
    const one = document.getElementById('one')!;
    one.getBoundingClientRect = () => ({ left: 0, top: 0, width: 80, height: 30, right: 80, bottom: 30, x: 0, y: 0, toJSON: () => ({}) });
    expect(runIntent('down', actions())).toBe(true);
    expect(document.activeElement).toBe(one);
    const keys: string[] = [];
    const onKey = (e: KeyboardEvent) => keys.push(e.key);
    window.addEventListener('keydown', onKey);
    expect(runIntent('back', actions())).toBe(false);
    window.removeEventListener('keydown', onKey);
    expect(keys).toEqual(['Escape']);
  });
});

describe('usePadInput', () => {
  it('reads a controller once a frame, with the latest actions, and not while suspended', () => {
    const frames: FrameRequestCallback[] = [];
    vi.stubGlobal('requestAnimationFrame', (run: FrameRequestCallback) => frames.push(run));
    vi.stubGlobal('cancelAnimationFrame', () => {
      frames.length = 0;
    });
    const buttons = Array.from({ length: 17 }, () => ({ pressed: false, value: 0 }));
    const pad = { index: 0, connected: true, mapping: 'standard', buttons, axes: [0, 0, 0, 0] };
    vi.stubGlobal('navigator', Object.assign(Object.create(navigator), { getGamepads: () => [pad] }));
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const press = (button: number, at: number) => {
      buttons[button] = { pressed: true, value: 1 };
      frames.shift()!(at);
      buttons[button] = { pressed: false, value: 0 };
      frames.shift()!(at + 16);
    };

    const first = actions();
    const second = actions();
    const view = renderHook(({ app }) => usePadInput(app), { initialProps: { app: first } });
    expect(frames).toHaveLength(1);
    frames.shift()!(0);
    // RT: forward.
    press(7, 16);
    expect(first.skip).toHaveBeenCalledWith(PAD_SEEK_S);
    expect(document.documentElement.getAttribute('data-ps-input')).toBe('pad');
    view.rerender({ app: second });
    press(7, 48);
    expect(second.skip).toHaveBeenCalledTimes(1);
    expect(first.skip).toHaveBeenCalledTimes(1);

    const resume = suspendPad();
    press(7, 80);
    expect(second.skip).toHaveBeenCalledTimes(1);
    resume();
    // A button held through the suspension would not count: the pad is listened to again once all are let go.
    frames.shift()!(100);
    press(7, 112);
    expect(second.skip).toHaveBeenCalledTimes(2);

    view.unmount();
    expect(frames).toHaveLength(0);
    // With no app listening there is nothing to suspend.
    expect(suspendPad()).toBeTypeOf('function');
  });

  it('asks first whether the press is taken (the offer of Big Picture), and then does nothing else', () => {
    const frames: FrameRequestCallback[] = [];
    vi.stubGlobal('requestAnimationFrame', (run: FrameRequestCallback) => frames.push(run));
    vi.stubGlobal('cancelAnimationFrame', () => {
      frames.length = 0;
    });
    const buttons = Array.from({ length: 17 }, () => ({ pressed: false, value: 0 }));
    const pad = { index: 0, connected: true, mapping: 'standard', buttons, axes: [0, 0, 0, 0] };
    vi.stubGlobal('navigator', Object.assign(Object.create(navigator), { getGamepads: () => [pad] }));
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const press = (button: number, at: number) => {
      buttons[button] = { pressed: true, value: 1 };
      frames.shift()!(at);
      buttons[button] = { pressed: false, value: 0 };
      frames.shift()!(at + 16);
    };
    // Taken the first time only.
    const woke = vi.fn().mockReturnValueOnce(true).mockReturnValue(false);
    const app = actions({ woke });
    const view = renderHook(() => usePadInput(app));
    frames.shift()!(0);
    press(7, 16);
    expect(woke).toHaveBeenCalledTimes(1);
    expect(app.skip).not.toHaveBeenCalled();
    press(7, 48);
    expect(woke).toHaveBeenCalledTimes(2);
    expect(app.skip).toHaveBeenCalledWith(PAD_SEEK_S);
    view.unmount();
  });
});
