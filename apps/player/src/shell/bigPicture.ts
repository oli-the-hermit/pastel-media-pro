/**
 * Big Picture: the app over the whole screen, above every other window, with everything drawn larger; for a TV and a
 * controller (Plan 8, Round M). The window itself is the Rust side's (`tv.rs`): full screen, always on top, the size.
 * Here is when: the top bar's button and F11, a launch with `--big-picture` (also while the app runs), the "Start
 * in Big Picture" setting, and the offer when a controller wakes (`BigPictureDialogs.tsx`). Only in the desktop app.
 *
 * While it is on, the root carries `data-mp-mode="tv"` and the design system's `data-ps-mode="tv"` (larger tiles,
 * type and controls, a focus ring seen from across a room), the mini player is closed, and nothing opens another
 * window, which would lie under this one (`blockedInBigPicture`). The bar at the top is `TvBar` then, the arrows
 * walk the whole window (`App`), and a field brings up a keyboard on the screen (`TvKeyboard`).
 */
import { useEffect, useSyncExternalStore } from 'react';
import { padInUse } from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { closeMini } from '../desktop';
import { getSettings, useSettings } from '../settings';

/** What the Rust side says (`tv_state`, `tv_set`). */
interface TvState {
  on: boolean;
  size: number;
  /** The launch asked for Big Picture; told once. */
  asked: boolean;
}

/** A launch asked for Big Picture while the app was running (`tv.rs`). */
const ENTER_EVENT = 'tv://enter';
/** Kept for the window's life: "Start in Big Picture" is for the start, not for a page that loads again. */
const STARTED_KEY = 'pastelmedia_big_picture_started';

/** Tauri's module, loaded once: the start and a first key may ask for it at the same moment. */
let core: Promise<typeof import('@tauri-apps/api/core')> | undefined;

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  core ??= import('@tauri-apps/api/core');
  return (await core).invoke<T>(cmd, args);
}

let on = false;
const listeners = new Set<() => void>();
const blockedListeners = new Set<() => void>();
const failedListeners = new Set<(reason: string) => void>();

function show(next: boolean): void {
  on = next;
  const root = document.documentElement;
  if (next) root.dataset.mpMode = root.dataset.psMode = 'tv';
  else {
    delete root.dataset.mpMode;
    delete root.dataset.psMode;
  }
  listeners.forEach((l) => l());
}

/** One change of the window at a time, in the order asked. */
let queue: Promise<void> = Promise.resolve();

/**
 * Enters or leaves Big Picture, or changes to the other (`'toggle'`, decided when its turn comes, so that two quick
 * presses go on and off again). Does nothing outside the desktop app.
 */
export function setBigPicture(wanted: boolean | 'toggle'): Promise<void> {
  queue = queue.then(async () => {
    const next = wanted === 'toggle' ? !on : wanted;
    if (next === on || !isDesktop()) return;
    // A video in the page's own full screen: that is left first, or leaving it later would take the window along.
    if (next && document.fullscreenElement) await document.exitFullscreen().catch(() => {});
    show(next);
    if (next) void closeMini().catch(() => {});
    try {
      await invoke<TvState>('tv_set', { on: next, size: getSettings().bigPictureSize });
    } catch (e) {
      show(!next);
      failedListeners.forEach((l) => l(String(e)));
    }
  });
  return queue;
}

export const enterBigPicture = () => setBigPicture(true);
export const leaveBigPicture = () => setBigPicture(false);
export const toggleBigPicture = () => setBigPicture('toggle');

export function isBigPicture(): boolean {
  return on;
}

/**
 * A remote or a controller is what is in use: Big Picture, or a controller in the normal window. Where a page
 * opens, the focus then goes to what is done there most (Play), and not to the way back.
 */
export function byRemote(): boolean {
  return on || padInUse();
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** Whether Big Picture is on. */
export function useBigPicture(): boolean {
  return useSyncExternalStore(subscribe, isBigPicture, isBigPicture);
}

/**
 * For what opens another window (a file dialog, the browser): in Big Picture it says `true`, the thing is not
 * done, and the person is told why (`onBlockedInBigPicture`).
 */
export function blockedInBigPicture(): boolean {
  if (!on) return false;
  blockedListeners.forEach((l) => l());
  return true;
}

/** Calls `listener` when something was not done because Big Picture is on. Returns how to stop. */
export function onBlockedInBigPicture(listener: () => void): () => void {
  blockedListeners.add(listener);
  return () => blockedListeners.delete(listener);
}

/** Calls `listener` when the window refused Big Picture. Returns how to stop. */
export function onBigPictureFailed(listener: (reason: string) => void): () => void {
  failedListeners.add(listener);
  return () => failedListeners.delete(listener);
}

function firstStart(): boolean {
  try {
    if (window.sessionStorage.getItem(STARTED_KEY)) return false;
    window.sessionStorage.setItem(STARTED_KEY, '1');
  } catch {
    // No storage: every load counts as the start.
  }
  return true;
}

/**
 * At the app's start: follows a window that is in Big Picture already (the page was loaded again), enters when the
 * launch or the setting asks for it, and from then on when a later launch asks. Returns how to stop listening.
 */
export function startBigPicture(): () => void {
  if (!isDesktop()) return () => {};
  let alive = true;
  let off: (() => void) | undefined;
  void (async () => {
    const first = firstStart();
    const state = await invoke<TvState>('tv_state').catch(() => null);
    if (!alive) return;
    if (state?.on) show(true);
    else if (state?.asked || (first && getSettings().startInBigPicture)) void setBigPicture(true);
    const { listen } = await import('@tauri-apps/api/event');
    const stop = await listen(ENTER_EVENT, () => void setBigPicture(true));
    if (alive) off = stop;
    else stop();
  })().catch(() => {});
  return () => {
    alive = false;
    off?.();
  };
}

/** F11 with nothing held: Big Picture on and off. */
export function isBigPictureKey(e: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'altKey' | 'metaKey' | 'shiftKey'>): boolean {
  return e.key === 'F11' && !e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey;
}

/**
 * Runs Big Picture for the main window: its start, F11, and the size, which is applied again when the setting
 * changes while it is on.
 */
export function useBigPictureWindow(): boolean {
  const active = useBigPicture();
  const { bigPictureSize } = useSettings();
  useEffect(() => startBigPicture(), []);
  useEffect(() => {
    if (!isDesktop()) return;
    const onKey = (e: KeyboardEvent) => {
      if (!isBigPictureKey(e) || e.repeat) return;
      e.preventDefault();
      void toggleBigPicture();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
  // Entering applies the size itself: only a change of the setting while it is on comes through here.
  useEffect(() => {
    if (isBigPicture() && isDesktop()) void invoke<TvState>('tv_set', { on: true, size: bigPictureSize }).catch(() => {});
  }, [bigPictureSize]);
  return active;
}

/** For tests: back to the normal window, with nobody listening. */
export function resetBigPicture(): void {
  queue = Promise.resolve();
  blockedListeners.clear();
  failedListeners.clear();
  if (on) show(false);
  try {
    window.sessionStorage.removeItem(STARTED_KEY);
  } catch {
    // Nothing kept.
  }
}
