/**
 * Watchlists: lists of films and series a person makes ("Friday's horror night"). The desktop app keeps them in the
 * library's database (watchlists.rs); the web version keeps them on the device. A title is in a list once.
 */
import { useEffect, useSyncExternalStore } from 'react';
import { isDesktop } from '@pastel-studio/desktop';
import type { LibSeries, LibVideo } from './library';
import { filmKeys, seriesKey } from './saved';

export interface WatchItem {
  kind: 'film' | 'series';
  /** The film's id, or the series' key. */
  key: string;
}

export interface Watchlist {
  id: number;
  name: string;
  description: string;
  /** Seconds since 1970. */
  createdAt: number;
  updatedAt: number;
  /** In order. A title the library does not have right now stays in the list, and is not shown. */
  items: WatchItem[];
}

/** A title of a list, found in the library. */
export type WatchTitle = { item: WatchItem; film: LibVideo; series?: undefined } | { item: WatchItem; series: LibSeries; film?: undefined };

const WEB_KEY = 'pastelmedia_watchlists';

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

let lists: Watchlist[] = [];
let snapshot: readonly Watchlist[] = lists;
let loading: Promise<void> | null = null;
const listeners = new Set<() => void>();
const now = () => Math.floor(Date.now() / 1000);

const same = (a: WatchItem, b: WatchItem) => a.kind === b.kind && a.key === b.key;
const once = (items: WatchItem[]) => items.filter((x, i) => items.findIndex((y) => same(x, y)) === i);

function emit() {
  // The one changed last first, as the database lists them.
  lists = [...lists].sort((a, b) => b.updatedAt - a.updatedAt || b.id - a.id);
  snapshot = lists;
  if (!isDesktop()) {
    try {
      window.localStorage.setItem(WEB_KEY, JSON.stringify(lists));
    } catch {
      /* the device's storage is full or off: they last until the page closes */
    }
  }
  listeners.forEach((l) => l());
}

function readWeb(): Watchlist[] {
  try {
    const stored = JSON.parse(window.localStorage.getItem(WEB_KEY) ?? '[]') as Watchlist[];
    return Array.isArray(stored) ? stored : [];
  } catch {
    return [];
  }
}

export function loadWatchlists(): Promise<void> {
  loading ??= (isDesktop() ? invoke<Watchlist[]>('watchlists_list') : Promise.resolve(readWeb())).then(
    (stored) => {
      lists = [...lists.filter((w) => !stored.some((s) => s.id === w.id)), ...stored];
      emit();
    },
    () => {},
  );
  return loading;
}

/** Every watchlist, the one changed last first. */
export function useWatchlists(): readonly Watchlist[] {
  useEffect(() => void loadWatchlists(), []);
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => snapshot,
  );
}

const put = (list: Watchlist) => {
  lists = [...lists.filter((w) => w.id !== list.id), list];
  emit();
};

/** A new watchlist, with these titles in it when some are given. */
export async function createWatchlist(name: string, description = '', items: WatchItem[] = []): Promise<Watchlist> {
  await loadWatchlists();
  const made: Watchlist = isDesktop()
    ? await invoke<Watchlist>('watchlist_create', { name, description })
    : { id: lists.reduce((m, w) => Math.max(m, w.id), 0) + 1, name: name.trim(), description: description.trim(), createdAt: now(), updatedAt: now(), items: [] };
  put(made);
  if (items.length > 0) await setWatchItems(made.id, items);
  return lists.find((w) => w.id === made.id) ?? made;
}

export async function updateWatchlist(id: number, name: string, description: string): Promise<void> {
  const before = lists.find((w) => w.id === id);
  if (!before) return;
  if (isDesktop()) await invoke<boolean>('watchlist_update', { id, name, description });
  put({ ...before, name: name.trim(), description: description.trim(), updatedAt: now() });
}

export async function deleteWatchlist(id: number): Promise<void> {
  if (isDesktop()) await invoke<boolean>('watchlist_delete', { id });
  lists = lists.filter((w) => w.id !== id);
  emit();
}

/** Makes these titles the list's, in this order: shown at once, taken back when it could not be saved. */
export async function setWatchItems(id: number, items: WatchItem[]): Promise<void> {
  const before = lists.find((w) => w.id === id);
  if (!before) return;
  put({ ...before, items: once(items), updatedAt: now() });
  if (!isDesktop()) return;
  try {
    await invoke<WatchItem[] | null>('watchlist_set', { id, items: once(items) });
  } catch (e) {
    put(before);
    throw e;
  }
}

/** Adds a title at the end of a list; false when it was in it. */
export async function addToWatchlist(id: number, item: WatchItem): Promise<boolean> {
  const before = lists.find((w) => w.id === id);
  if (!before || before.items.some((x) => same(x, item))) return false;
  await setWatchItems(id, [...before.items, item]);
  return true;
}

export const itemOfFilm = (film: LibVideo): WatchItem => ({ kind: 'film', key: film.id });
export const itemOfSeries = (series: LibSeries): WatchItem => ({ kind: 'series', key: seriesKey(series) });

/** A list's titles that the library has right now, in its order. */
export function titlesOf(items: readonly WatchItem[], films: LibVideo[], series: LibSeries[]): WatchTitle[] {
  return items.flatMap((item): WatchTitle[] => {
    if (item.kind === 'series') {
      const s = series.find((x) => seriesKey(x) === item.key);
      return s ? [{ item, series: s }] : [];
    }
    const f = films.find((x) => filmKeys(x).includes(item.key));
    return f ? [{ item, film: f }] : [];
  });
}

/** The films and series that were saved and that the library has right now, the one saved last first. */
export function savedTitles(saved: readonly { kind: string; key: string; addedAt: number }[], films: LibVideo[], series: LibSeries[]): WatchTitle[] {
  return saved
    .filter((s) => s.kind === 'film' || s.kind === 'series')
    .sort((a, b) => b.addedAt - a.addedAt)
    .flatMap((s) => titlesOf([{ kind: s.kind as 'film' | 'series', key: s.key }], films, series));
}

/** For tests: forget everything. */
export function resetWatchlists(): void {
  lists = [];
  snapshot = lists;
  loading = null;
  listeners.forEach((l) => l());
}
