import { renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { reloadSettings, updateSettings } from '../settings';
import {
  blockedInBigPicture, enterBigPicture, isBigPicture, isBigPictureKey, leaveBigPicture, onBigPictureFailed, onBlockedInBigPicture, resetBigPicture, startBigPicture,
  toggleBigPicture, useBigPictureWindow,
} from './bigPicture';

// The desktop app, stood in for: what the Rust side is asked, and the event a later launch sends.
const desktop = vi.hoisted(() => ({
  on: true,
  invoke: vi.fn(),
  heard: [] as { name: string; run: () => void }[],
  stopped: 0,
  closeMini: vi.fn(() => Promise.resolve()),
}));
vi.mock('@pastel-studio/desktop', async (original) => ({ ...(await original<typeof import('@pastel-studio/desktop')>()), isDesktop: () => desktop.on }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: desktop.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: (name: string, run: () => void) => {
    desktop.heard.push({ name, run });
    return Promise.resolve(() => {
      desktop.stopped += 1;
    });
  },
}));
vi.mock('../desktop', () => ({ closeMini: desktop.closeMini }));

/** The Rust side: says what `tv_state` is told to, and takes every `tv_set`. */
const rust = (state: { on?: boolean; asked?: boolean } = {}) =>
  desktop.invoke.mockImplementation((cmd: string, args?: { on: boolean; size: number }) =>
    Promise.resolve(cmd === 'tv_state' ? { on: false, size: 100, asked: false, ...state } : { on: args?.on, size: args?.size, asked: false }),
  );
const sets = () => desktop.invoke.mock.calls.filter(([cmd]) => cmd === 'tv_set').map(([, args]) => args);
const mode = () => document.documentElement.getAttribute('data-mp-mode');

beforeEach(() => {
  reloadSettings();
  rust();
});

afterEach(() => {
  resetBigPicture();
  desktop.on = true;
  desktop.invoke.mockReset();
  desktop.closeMini.mockClear();
  desktop.heard.length = 0;
  desktop.stopped = 0;
});

describe('Big Picture', () => {
  it('asks the window for full screen at the size of the settings, marks the page and closes the mini player', async () => {
    updateSettings({ bigPictureSize: 150 });
    await enterBigPicture();
    expect(isBigPicture()).toBe(true);
    expect(mode()).toBe('tv');
    // The design system draws its TV sizes.
    expect(document.documentElement.getAttribute('data-ps-mode')).toBe('tv');
    expect(sets()).toEqual([{ on: true, size: 150 }]);
    expect(desktop.closeMini).toHaveBeenCalledTimes(1);
    // Asked again while on: nothing more.
    await enterBigPicture();
    expect(sets()).toHaveLength(1);

    await leaveBigPicture();
    expect(isBigPicture()).toBe(false);
    expect(mode()).toBeNull();
    expect(sets()[1]).toEqual({ on: false, size: 150 });
    expect(desktop.closeMini).toHaveBeenCalledTimes(1);
  });

  it('goes on and off in the order asked', async () => {
    void toggleBigPicture();
    void toggleBigPicture();
    await toggleBigPicture();
    expect(sets().map((s) => s.on)).toEqual([true, false, true]);
    expect(isBigPicture()).toBe(true);
  });

  it('stays in the normal window, and says why, when the window refuses', async () => {
    desktop.invoke.mockImplementation((cmd: string) => (cmd === 'tv_set' ? Promise.reject('no window') : Promise.resolve({ on: false, size: 100, asked: false })));
    const failed = vi.fn();
    const stop = onBigPictureFailed(failed);
    await enterBigPicture();
    expect(isBigPicture()).toBe(false);
    expect(mode()).toBeNull();
    expect(failed).toHaveBeenCalledWith('no window');
    stop();
  });

  it('does nothing outside the desktop app', async () => {
    desktop.on = false;
    await enterBigPicture();
    expect(isBigPicture()).toBe(false);
    expect(desktop.invoke).not.toHaveBeenCalled();
    expect(startBigPicture()).toBeTypeOf('function');
    expect(desktop.invoke).not.toHaveBeenCalled();
  });

  it('keeps what opens another window from being done, and tells', async () => {
    const told = vi.fn();
    const stop = onBlockedInBigPicture(told);
    expect(blockedInBigPicture()).toBe(false);
    expect(told).not.toHaveBeenCalled();
    await enterBigPicture();
    expect(blockedInBigPicture()).toBe(true);
    expect(told).toHaveBeenCalledTimes(1);
    stop();
    expect(blockedInBigPicture()).toBe(true);
    expect(told).toHaveBeenCalledTimes(1);
  });

  it('takes F11 with nothing held as its key', () => {
    const key = (over: Partial<KeyboardEvent>) => ({ key: 'F11', ctrlKey: false, altKey: false, metaKey: false, shiftKey: false, ...over });
    expect(isBigPictureKey(key({}))).toBe(true);
    expect(isBigPictureKey(key({ altKey: true }))).toBe(false);
    expect(isBigPictureKey(key({ shiftKey: true }))).toBe(false);
    expect(isBigPictureKey(key({ key: 'F' }))).toBe(false);
  });
});

describe('the start of Big Picture', () => {
  it('enters when the launch asked for it', async () => {
    rust({ asked: true });
    const stop = startBigPicture();
    await waitFor(() => expect(isBigPicture()).toBe(true));
    expect(sets()).toEqual([{ on: true, size: 125 }]);
    stop();
  });

  it('enters when the setting says so, at the start only', async () => {
    updateSettings({ startInBigPicture: true });
    const stop = startBigPicture();
    await waitFor(() => expect(isBigPicture()).toBe(true));
    await leaveBigPicture();
    stop();
    // The page loaded again in the same window: it was left, and stays left.
    const again = startBigPicture();
    await waitFor(() => expect(desktop.heard).toHaveLength(2));
    expect(isBigPicture()).toBe(false);
    again();
  });

  it('follows a window that is in Big Picture already, without asking for it again', async () => {
    rust({ on: true });
    const stop = startBigPicture();
    await waitFor(() => expect(isBigPicture()).toBe(true));
    expect(sets()).toEqual([]);
    stop();
  });

  it('stays in the normal window when nothing asks, and enters when a later launch does', async () => {
    const stop = startBigPicture();
    await waitFor(() => expect(desktop.heard).toHaveLength(1));
    expect(isBigPicture()).toBe(false);
    expect(desktop.heard[0].name).toBe('tv://enter');
    desktop.heard[0].run();
    await waitFor(() => expect(isBigPicture()).toBe(true));
    stop();
    expect(desktop.stopped).toBe(1);
  });
});

describe('useBigPictureWindow', () => {
  const press = (init: KeyboardEventInit) => window.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init }));

  it('turns Big Picture on and off with F11, and not with a key that repeats', async () => {
    const view = renderHook(() => useBigPictureWindow());
    await waitFor(() => expect(desktop.heard).toHaveLength(1));
    expect(press({ key: 'F11' })).toBe(false);
    await waitFor(() => expect(view.result.current).toBe(true));
    expect(press({ key: 'F11', repeat: true })).toBe(true);
    expect(press({ key: 'F11', ctrlKey: true })).toBe(true);
    press({ key: 'F11' });
    await waitFor(() => expect(view.result.current).toBe(false));
    expect(sets().map((s) => s.on)).toEqual([true, false]);
  });

  it('applies a size chosen while it is on', async () => {
    renderHook(() => useBigPictureWindow());
    await enterBigPicture();
    expect(sets()).toEqual([{ on: true, size: 125 }]);
    updateSettings({ bigPictureSize: 100 });
    await waitFor(() => expect(sets()).toEqual([{ on: true, size: 125 }, { on: true, size: 100 }]));
    // In the normal window a new size waits for the next time.
    await leaveBigPicture();
    updateSettings({ bigPictureSize: 150 });
    await new Promise((r) => setTimeout(r, 20));
    expect(sets()).toHaveLength(3);
  });
});
