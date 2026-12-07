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

/**
 * What the engine looks up by itself when a video is asked for, so the page asks at once (Plan 8, Round P): where
 * the file was left (`resume`) and what was chosen for it before, kept with `choicePath` or with its series.
 * `languages` is what Settings say, for what was never chosen.
 */
export interface StartLookup {
  resume: boolean;
  choicePath: string;
  series?: string;
  languages: StartLanguages;
}

/** What the engine answers: where the file starts, in seconds (0: its beginning), and what was chosen for it before. */
export interface Started {
  start: number;
  choice: Choice | null;
}

/** The file whose first frame the engine said is showing; nothing from the moment another file is asked for. */
let shown = '';
const shownWatchers = new Set<() => void>();
const setShown = (path: string) => {
  shown = path;
  shownWatchers.forEach((w) => w());
};
let hearing = false;
/** The engine says when a file's first frame shows (`engine://picture`, with the file's path): heard once, for the window's life. */
function hearPictures() {
  if (hearing || !isDesktop()) return;
  hearing = true;
  void import('@tauri-apps/api/event')
    .then(({ listen }) => listen<string>('engine://picture', (e) => setShown(e.payload)))
    .catch(() => (hearing = false));
}

export const engine = {
  /**
   * Plays a file, with the languages that come first in it: from `start` seconds in when given (for that file only),
   * or, with `lookup`, from where the engine finds it was left.
   */
  load: (path: string, start?: number, languages?: StartLanguages, lookup?: StartLookup) => {
    const answered = perf.loadAsked();
    setShown('');
    return invoke<Started>('engine_load', { path, start: start && start > 0 ? start : null, languages: languages ?? null, lookup: lookup ?? null }).then(
      (started) => {
        answered(true);
        return started;
      },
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
  /** The file whose first frame the engine said is showing; '' while one that was asked for has not shown it. */
  shown: string;
}

const POLL_MS = 250;
/** While a file that was asked for has not shown its first frame, the engine is looked at this often instead. */
const HURRY_MS = 50;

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
 * Whether the engine is showing this file's picture: it said so (`shown`, the file it named), or its window is up
 * and a frame is in it. `sinceMs` is how long ago the file was asked for: a file whose frames mpv can't count, or whose path it reports differently, still
 * counts once its window has been up a while, so a video is never left behind the loading layer.
 */
export function hasPicture(s: EngineStatus, path: string, sinceMs: number, shown = ''): boolean {
  // The engine said so itself: no need to wait for the next look at it.
  if (shown === path) return true;
  if (s.voReady !== 'yes') return sinceMs > 6000 && !!s.path;
  if (s.path === path && (Number(s.frame) >= 1 || Number(s.pos) > 0.15)) return true;
  return sinceMs > 2500;
}

/**
 * The engine's state, polled four times a second (the S7 pattern). A file's first frame is not waited for that
 * long: the engine says when it shows, and it is looked at more often from the moment a file is asked for until then.
 */
export function useEngine(): Engine {
  const [status, setStatus] = useState<EngineStatus>({ ready: false });
  const [shownPath, setShownPath] = useState(shown);
  useEffect(() => {
    if (!isDesktop()) return;
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    // Not for ever: a file that never shows a picture (a song, one that can't be opened) is looked at as usual again.
    let hurryUntil = 0;
    const tick = async () => {
      clearTimeout(timer);
      try {
        const s = await engine.status();
        if (alive) setStatus(s);
      } catch {
        /* the window is closing */
      }
      if (alive) timer = setTimeout(tick, Date.now() < hurryUntil ? HURRY_MS : POLL_MS);
    };
    const changed = () => {
      setShownPath(shown);
      hurryUntil = shown ? 0 : Date.now() + 3000;
      void tick();
    };
    shownWatchers.add(changed);
    hearPictures();
    void tick();
    return () => {
      alive = false;
      clearTimeout(timer);
      shownWatchers.delete(changed);
    };
  }, []);
  return useMemo(() => {
    const run = (p: Promise<unknown>) => void p.catch(() => {});
    return {
      ...toState(status),
      status,
      shown: shownPath,
      play: () => run(engine.set('pause', 'no')),
      pause: () => run(engine.set('pause', 'yes')),
      toggle: () => run(engine.command('cycle', 'pause')),
      seek: (t: number) => run(engine.command('seek', String(t), 'absolute')),
      skip: (d: number) => run(engine.command('seek', String(d), 'relative')),
      setVolume: (v: number) => run(engine.set('volume', String(Math.round(v * 100)))),
      toggleMute: () => run(engine.command('cycle', 'mute')),
      setRate: (r: number) => run(engine.set('speed', String(r))),
    };
  }, [status, shownPath]);
}
