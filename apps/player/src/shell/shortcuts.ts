/**
 * The player's keyboard shortcuts, listed in Help. They act only while something plays, never while typing or
 * inside a dialog, and the arrows only when no control has focus (elsewhere they move through lists and grids, D14,
 * and from one row, grid or button of a page to the next: `useSpatialFocus` in `App`). The pages' own keys are in `pageKeys.ts`.
 */
import { useEffect } from 'react';
import type { Playback } from '../media/playback';

export type ShortcutAction = 'toggle' | 'back' | 'forward' | 'louder' | 'quieter' | 'mute' | 'next' | 'previous' | 'play' | 'pause' | 'stop' | 'rewind' | 'fastForward';

export interface KeyLike {
  key: string;
  ctrlKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  /** The element the key went to. */
  target: EventTarget | null;
}

/** Where keys are text: no shortcut acts there. */
export const TYPING = 'input, textarea, select, [contenteditable=""], [contenteditable="true"]';
/** Space and Enter already press these: the shortcut would do it twice. */
const PRESSABLE = 'button, a[href], [role="button"], [role="slider"], [role="tab"], [role="menuitem"], [role="option"], [role="switch"], [role="checkbox"]';
const ARROWS: Record<string, ShortcutAction> = { ArrowLeft: 'back', ArrowRight: 'forward', ArrowUp: 'louder', ArrowDown: 'quieter' };
const LETTERS: Record<string, ShortcutAction> = { ' ': 'toggle', k: 'toggle', m: 'mute', n: 'next', p: 'previous' };
/** The media keys of a keyboard or a remote. They are no text and press nothing, so they act wherever the focus is. */
const MEDIA: Record<string, ShortcutAction> = {
  MediaPlayPause: 'toggle',
  MediaPlay: 'play',
  MediaPause: 'pause',
  MediaStop: 'stop',
  MediaTrackNext: 'next',
  MediaTrackPrevious: 'previous',
  MediaRewind: 'rewind',
  MediaFastForward: 'fastForward',
};

/** What a key does, or `null` when it is not a shortcut here. */
export function shortcutFor(e: KeyLike): ShortcutAction | null {
  if (e.ctrlKey || e.altKey || e.metaKey) return null;
  if (e.key in MEDIA) return MEDIA[e.key];
  const el = e.target instanceof Element ? e.target : null;
  if (el?.closest(TYPING) || el?.closest('[role="dialog"]')) return null;
  const onControl = !!el && el !== document.body && !!el.closest(`${PRESSABLE}, [tabindex]`);
  if (e.key in ARROWS) return onControl ? null : ARROWS[e.key];
  const letter = LETTERS[e.key.length === 1 ? e.key.toLowerCase() : ''];
  if (!letter) return null;
  if (letter === 'toggle' && e.key === ' ' && el?.closest(PRESSABLE)) return null;
  return letter;
}

const SEEK_S = 5;
/** How far a remote's rewind and fast-forward keys go, in seconds. */
const MEDIA_SEEK_S = 10;
const VOLUME_STEP = 0.05;

/** Runs the shortcuts on the window while something plays. */
export function usePlayerShortcuts(playback: Playback): void {
  const active = !!playback.current || !!playback.video;
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      // The video player has keys of its own while it has focus: what it did is not done twice.
      if (e.defaultPrevented) return;
      const action = shortcutFor(e);
      if (!action) return;
      const m = playback.engine;
      e.preventDefault();
      if (action === 'toggle') m.toggle();
      else if (action === 'back') m.skip(-SEEK_S);
      else if (action === 'forward') m.skip(SEEK_S);
      else if (action === 'louder') m.setVolume(Math.min(1, m.volume + VOLUME_STEP));
      else if (action === 'quieter') m.setVolume(Math.max(0, m.volume - VOLUME_STEP));
      else if (action === 'mute') m.toggleMute();
      else if (action === 'next') playback.next();
      else if (action === 'previous') playback.previous();
      else if (action === 'play') m.play();
      else if (action === 'pause') m.pause();
      else if (action === 'stop') playback.stop();
      else if (action === 'rewind') m.skip(-MEDIA_SEEK_S);
      else m.skip(MEDIA_SEEK_S);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [active, playback]);
}
