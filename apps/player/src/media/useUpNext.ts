import { useCallback, useEffect, useRef, useState } from 'react';
import type { MediaController } from '@pastel-studio/react';
import { useSettings } from '../settings';
import type { LibVideo } from './library';
import { ASK_AFTER, COUNTDOWN, upNextFrom, type FileChapter } from './watching';

const TICK_MS = 250;

export interface UpNextState {
  shown: boolean;
  /** Seconds until it plays by itself; nothing when it does not. */
  seconds: number | undefined;
  /** Several played by themselves and nobody touched anything: it asks first. */
  asking: boolean;
  playNow: () => void;
  /** Leaves the credits playing; when it asks, stops. */
  cancel: () => void;
}

/**
 * The next episode, near the end of one: shown where the credits start (or for the last seconds), it plays after ten
 * seconds, which pause with the video. After three that started by themselves with nobody touching anything, it asks.
 */
export function useUpNext({ video, next, ready, media, chapters, onPlay, onStop }: {
  video: LibVideo | null;
  next: LibVideo | null;
  /** The video's own picture is up: its time and length are the engine's. */
  ready: boolean;
  media: MediaController;
  chapters: FileChapter[];
  /** Plays the next one; the video that plays now counts as watched. */
  onPlay: (watched: boolean) => void;
  onStop: () => void;
}): UpNextState {
  const { playNext: auto } = useSettings();
  const path = video?.path ?? '';
  const [left, setLeft] = useState(COUNTDOWN);
  const [dismissed, setDismissed] = useState('');
  const [inRow, setInRow] = useState(0);
  const near = ready && !!next && media.duration > 0 && (media.ended || media.currentTime >= upNextFrom(media.duration, chapters));
  const shown = near && dismissed !== path;
  const asking = shown && auto && inRow >= ASK_AFTER;
  const counting = shown && auto && !asking && (media.playing || media.ended);

  // Somebody is there: what started by itself no longer counts. A pointer that only moved may be a nudge of the table.
  useEffect(() => {
    const here = () => setInRow(0);
    window.addEventListener('keydown', here);
    window.addEventListener('pointerdown', here);
    return () => {
      window.removeEventListener('keydown', here);
      window.removeEventListener('pointerdown', here);
    };
  }, []);

  // Moving back before the credits starts over, also for a card that was put away.
  useEffect(() => {
    if (near) return;
    setLeft(COUNTDOWN);
    setDismissed('');
  }, [near, path]);

  useEffect(() => {
    if (!counting) return;
    const id = window.setInterval(() => setLeft((s) => Math.max(0, s - TICK_MS / 1000)), TICK_MS);
    return () => window.clearInterval(id);
  }, [counting]);

  const play = useRef(onPlay);
  play.current = onPlay;
  const started = useRef('');
  useEffect(() => {
    if (path !== started.current) started.current = '';
  }, [path]);
  useEffect(() => {
    if (!counting || left > 0 || started.current === path) return;
    started.current = path;
    setInRow((n) => n + 1);
    play.current(true);
  }, [counting, left, path]);

  const playNow = useCallback(() => play.current(true), []);
  const cancel = () => {
    if (asking) onStop();
    else setDismissed(path);
  };
  return { shown, seconds: shown && auto && !asking ? left : undefined, asking, playNow, cancel };
}
