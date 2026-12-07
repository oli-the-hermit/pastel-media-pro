/**
 * The playback engine (libmpv in the Rust side) as the design system's MediaController. In a plain browser
 * there is no engine: the controller stays idle and its actions do nothing.
 */
import { useEffect, useMemo, useState } from 'react';
import { INITIAL_MEDIA_STATE, type MediaController, type MediaState } from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { perf } from '../perf';
import { strings } from '../strings';
import type { Choice, FileChapter, StartLanguages, Track } from './watching';

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

/** What `engine_status` returns; mpv's properties as strings, empty until something loads. */
export interface EngineStatus {
  ready: boolean;
  error?: string | null;
  path?: string;
  pos?: string;
  dur?: string;
  pause?: string;
  volume?: string;
  mute?: string;
  speed?: string;
  eof?: string;
  idle?: string;
  buffering?: string;
  /** The audio and subtitle track that are on ('no' for none), and how many tracks and chapters the file has. */
  aid?: string;
  sid?: string;
  tracks?: string;
  chapters?: string;
  /** Seconds: how much later than the picture they come. */
  subDelay?: string;
  audioDelay?: string;
  video?: string;
  /** The picture's size as shown (aspect and rotation applied); empty for a song and until it is known. */
  dwidth?: string;
  dheight?: string;
  /** 'yes' once mpv's window for the picture is up. */
  voReady?: string;
  /** The frame being shown, counted from the start; empty when mpv can't tell. */
  frame?: string;
  /** The last file mpv could not open; `seq` grows with each failure. */
  loadError?: { seq: number; path: string; reason: string } | null;
}

export const engine = {
  /** Plays a file, from `start` seconds in when given (for that file only), with the languages that come first in it. */
  load: (path: string, start?: number, languages?: StartLanguages) => {
    const answered = perf.loadAsked();
    return invoke<void>('engine_load', { path, start: start && start > 0 ? start : null, languages: languages ?? null }).then(
      () => answered(true),
      (e: unknown) => {
        answered(false);
        throw e;
      },
    );
  },
  /** What can be chosen in the file that is open. */
  tracks: () => invoke<{ path: string; tracks: Track[]; chapters: FileChapter[] }>('engine_tracks'),
  /** Adds a subtitle file the person picks; false when they picked none. */
  pickSubtitle: () => invoke<boolean>('engine_pick_subtitle', { title: strings.watch.pickSubtitle, label: strings.details.subtitles }),
  command: (...args: string[]) => invoke<number>('engine_command', { args }),
  set: (name: string, value: string) => invoke<number>('engine_set', { name, value }),
  status: () => invoke<EngineStatus>('engine_status'),
};

/** What was chosen for a video before, or for its series; nothing when nothing was, or outside the desktop app. */
export async function choiceOf(path: string, series?: string): Promise<Choice | null> {
  if (!isDesktop()) return null;
  return invoke<Choice | null>('choice_get', { path, series: series ?? null }).catch(() => null);
}

/** Remembers a choice; what it says nothing about stays as it was. */
export function keepChoice(path: string, series: string | undefined, choice: Partial<Choice>): void {
  if (!isDesktop()) return;
  void invoke('choice_set', { path, series: series ?? null, choice: { audio: choice.audio ?? null, subtitles: choice.subtitles ?? null } }).catch(() => {});
}

export interface Engine extends MediaController {
  status: EngineStatus;
}

const POLL_MS = 250;

function toState(s: EngineStatus): MediaState {
  const loaded = !!s.path && s.idle !== 'yes';
  return {
    ...INITIAL_MEDIA_STATE,
    playing: loaded && s.pause === 'no' && s.eof !== 'yes',
    currentTime: Number(s.pos) || 0,
    duration: Number(s.dur) || 0,
    volume: (Number(s.volume) || 0) / 100,
    muted: s.mute === 'yes',
    rate: Number(s.speed) || 1,
    waiting: s.buffering === 'yes',
    ended: s.eof === 'yes',
    width: Number(s.dwidth) || 0,
    height: Number(s.dheight) || 0,
  };
}

/**
 * Whether the engine is showing this file's picture: its window is up and a frame is in it. `sinceMs` is how long
 * ago the file was asked for: a file whose frames mpv can't count, or whose path it reports differently, still
 * counts once its window has been up a while, so a video is never left behind the loading layer.
 */
export function hasPicture(s: EngineStatus, path: string, sinceMs: number): boolean {
  if (s.voReady !== 'yes') return sinceMs > 6000 && !!s.path;
  if (s.path === path && (Number(s.frame) >= 1 || Number(s.pos) > 0.15)) return true;
  return sinceMs > 2500;
}

/** The engine's state, polled four times a second (the S7 pattern). */
export function useEngine(): Engine {
  const [status, setStatus] = useState<EngineStatus>({ ready: false });
  useEffect(() => {
    if (!isDesktop()) return;
    let alive = true;
    const tick = async () => {
      try {
        const s = await engine.status();
        if (alive) setStatus(s);
      } catch {
        /* the window is closing */
      }
    };
    const id = setInterval(tick, POLL_MS);
    void tick();
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, []);
  return useMemo(() => {
    const run = (p: Promise<unknown>) => void p.catch(() => {});
    return {
      ...toState(status),
      status,
      play: () => run(engine.set('pause', 'no')),
      pause: () => run(engine.set('pause', 'yes')),
      toggle: () => run(engine.command('cycle', 'pause')),
      seek: (t: number) => run(engine.command('seek', String(t), 'absolute')),
      skip: (d: number) => run(engine.command('seek', String(d), 'relative')),
      setVolume: (v: number) => run(engine.set('volume', String(Math.round(v * 100)))),
      toggleMute: () => run(engine.command('cycle', 'mute')),
      setRate: (r: number) => run(engine.set('speed', String(r))),
    };
  }, [status]);
}
