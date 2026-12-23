/**
 * What a person keeps in their Library: songs they like, albums, films and series they saved, the upright videos they
 * like (a list of its own, beside Saved); and the titles they took off Continue watching. The desktop app keeps them in the library's database (saved.rs); the web version keeps them
 * on the device, so the pages can be tried in a browser.
 */
import { useEffect, useSyncExternalStore } from 'react';
import { isDesktop } from '@pastel-studio/desktop';
import type { LibSeries, LibVideo } from './library';
import { filesOf } from './parts';

/** `hide` takes a title off Continue watching; `nofeed` keeps an upright video out of its feed. */
export type SavedKind = 'song' | 'album' | 'film' | 'series' | 'hide' | 'like' | 'nofeed';

export interface Saved {
  kind: SavedKind;
  /** A song's or a film's id, an album's artist and title (`albumKey`), a series' key. */
  key: string;
  /** Seconds since 1970. */
  addedAt: number;
}

const WEB_KEY = 'pastelmedia_saved';

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

const idOf = (kind: SavedKind, key: string) => `${kind}:${key}`;

let kept = new Map<string, Saved>();
let snapshot: ReadonlyMap<string, Saved> = kept;
let loading: Promise<void> | null = null;
const listeners = new Set<() => void>();

function emit() {
  snapshot = new Map(kept);
  if (!isDesktop()) {
    try {
      window.localStorage.setItem(WEB_KEY, JSON.stringify([...kept.values()]));
    } catch {
      /* the device's storage is full or off: they last until the page closes */
    }
  }
  listeners.forEach((l) => l());
}

function readWeb(): Saved[] {
  try {
    const stored = JSON.parse(window.localStorage.getItem(WEB_KEY) ?? '[]') as Saved[];
    return Array.isArray(stored) ? stored : [];
  } catch {
    return [];
  }
}

export function loadSaved(): Promise<void> {
  loading ??= (isDesktop() ? invoke<Saved[]>('saved_list') : Promise.resolve(readWeb())).then(
    (list) => {
      // One kept while the list was on its way stays.
      kept = new Map([...list.map((s) => [idOf(s.kind, s.key), s] as const), ...kept]);
      snapshot = new Map(kept);
      listeners.forEach((l) => l());
    },
    () => {},
  );
  return loading;
}

/** Everything kept, by kind and key; read the first time something shows it. */
export function useSaved(): ReadonlyMap<string, Saved> {
  useEffect(() => void loadSaved(), []);
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => snapshot,
  );
}

export const isSaved = (saved: ReadonlyMap<string, Saved>, kind: SavedKind, key: string) => saved.has(idOf(kind, key));

/** The kept things of a kind, the latest first. */
export function savedOf(saved: ReadonlyMap<string, Saved>, kind: SavedKind): Saved[] {
  return [...saved.values()].filter((s) => s.kind === kind).sort((a, b) => b.addedAt - a.addedAt);
}

/** Keeps something, or lets it go. Shown at once; taken back when it could not be saved. */
export async function setSaved(kind: SavedKind, key: string, on: boolean): Promise<void> {
  const id = idOf(kind, key);
  const before = kept.get(id);
  const put = (s: Saved | undefined) => {
    kept = new Map(kept);
    if (s) kept.set(id, s);
    else kept.delete(id);
    emit();
  };
  put(on ? { kind, key, addedAt: Math.floor(Date.now() / 1000) } : undefined);
  if (!isDesktop()) return;
  try {
    await invoke<void>('saved_set', { kind, key, on });
  } catch (e) {
    put(before);
    throw e;
  }
}

/** An album's key: its artist and title, since its id changes with the library. */
export const albumKey = (album: { artist: string; title: string; said?: { artist: string; title: string } }) => {
  // By what its files call it: an album the person renamed keeps its heart.
  const { artist, title } = album.said ?? album;
  return `${artist}\n${title}`.toLowerCase();
};
export const seriesKey = (series: LibSeries) => series.key ?? series.id;

/** Any of a film's files may be the one that was kept: the best of them, which names it, can change. */
export function filmKeys(film: LibVideo): string[] {
  return [film.id, ...filesOf(film).map((f) => f.id).filter((id) => id !== film.id)];
}

/** Whether a film is saved, whichever of its files it was saved by. */
export const filmSaved = (saved: ReadonlyMap<string, Saved>, film: LibVideo) => filmKeys(film).some((k) => isSaved(saved, 'film', k));

/** Saves a film, or lets it go by whichever of its files it was saved by. */
export async function saveFilm(saved: ReadonlyMap<string, Saved>, film: LibVideo): Promise<void> {
  const by = filmKeys(film).filter((k) => isSaved(saved, 'film', k));
  if (by.length === 0) return setSaved('film', film.id, true);
  for (const key of by) await setSaved('film', key, false);
}

/** Whether an upright video is liked, whichever of its files it was liked by. */
export const videoLiked = (saved: ReadonlyMap<string, Saved>, video: LibVideo) => filmKeys(video).some((k) => isSaved(saved, 'like', k));

/** Likes a video, or takes the like back by whichever of its files it was given. */
export async function likeVideo(saved: ReadonlyMap<string, Saved>, video: LibVideo): Promise<void> {
  const by = filmKeys(video).filter((k) => isSaved(saved, 'like', k));
  if (by.length === 0) return setSaved('like', video.id, true);
  for (const key of by) await setSaved('like', key, false);
}

/** Whether an upright video was taken out of the feed, whichever of its files it was taken out by. */
export const videoOffFeed = (saved: ReadonlyMap<string, Saved>, video: LibVideo) => filmKeys(video).some((k) => isSaved(saved, 'nofeed', k));

/** Takes an upright video out of the feed, or shows it there again. */
export async function keepOffFeed(saved: ReadonlyMap<string, Saved>, video: LibVideo, off: boolean): Promise<void> {
  const by = filmKeys(video).filter((k) => isSaved(saved, 'nofeed', k));
  if (off) return by.length === 0 ? setSaved('nofeed', video.id, true) : undefined;
  for (const key of by) await setSaved('nofeed', key, false);
}

/** For tests: forget everything. */
export function resetSaved(): void {
  kept = new Map();
  snapshot = kept;
  loading = null;
  listeners.forEach((l) => l());
}
