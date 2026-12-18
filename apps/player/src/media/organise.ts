/**
 * A person's own labels and collections, as Pastel Studio Pro has them: a label is a plain name (matched without
 * case), a collection a named group that can be pinned; a film, a clip or a series can have several of each. The
 * desktop app keeps them in the library's database (organise.rs); the web version keeps them on the device, so the
 * pages can be tried in a browser. A change shows at once and is taken back when it could not be kept.
 */
import { useEffect, useSyncExternalStore } from 'react';
import { isDesktop } from '@pastel-studio/desktop';
import type { LibSeries, LibVideo } from './library';
import { byName } from './listing';
import { filmKeys, seriesKey } from './saved';
import type { Shelves } from './streaming';
import type { WatchItem } from './watchlists';

export interface Label {
  name: string;
  /** Seconds since 1970. */
  createdAt: number;
  /** When a title last took it. */
  usedAt: number;
}

export interface Collection {
  id: number;
  name: string;
  pinned: boolean;
  createdAt: number;
  usedAt: number;
}

interface Tag extends WatchItem {
  label: string;
}

interface Member extends WatchItem {
  collection: number;
  addedAt: number;
}

/** Everything organised, as it is kept: the labels and collections there are, and which titles have which. */
export interface Organise {
  labels: Label[];
  collections: Collection[];
  tags: Tag[];
  members: Member[];
}

/** The same, with each title's own looked up once: by `film:v12` or `series:dark`. */
export interface Organised extends Organise {
  labelsBy: ReadonlyMap<string, string[]>;
  collectionsBy: ReadonlyMap<string, number[]>;
}

/** A title that can be organised: a film or a clip, or a series. */
export type OrgTitle = { video: LibVideo; series?: undefined } | { series: LibSeries; video?: undefined };

const WEB_KEY = 'pastelmedia_organise';
const EMPTY: Organise = { labels: [], collections: [], tags: [], members: [] };

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

const idOf = (item: WatchItem) => `${item.kind}:${item.key}`;
const fold = (name: string) => name.toLocaleLowerCase();
/** A name as it is kept: trimmed, its spaces single. */
export const tidyName = (name: string) => name.split(/\s+/).filter(Boolean).join(' ');
const now = () => Math.floor(Date.now() / 1000);

function index(kept: Organise): Organised {
  const [labelsBy, collectionsBy] = [new Map<string, string[]>(), new Map<string, number[]>()];
  for (const t of kept.tags) labelsBy.set(idOf(t), [...(labelsBy.get(idOf(t)) ?? []), t.label]);
  for (const m of kept.members) collectionsBy.set(idOf(m), [...(collectionsBy.get(idOf(m)) ?? []), m.collection]);
  return { ...kept, labelsBy, collectionsBy };
}

let kept: Organise = EMPTY;
let snapshot: Organised = index(kept);
let loading: Promise<void> | null = null;
const listeners = new Set<() => void>();

function put(next: Organise) {
  kept = next;
  snapshot = index(kept);
  if (!isDesktop()) {
    try {
      window.localStorage.setItem(WEB_KEY, JSON.stringify(kept));
    } catch {
      /* the device's storage is full or off: they last until the page closes */
    }
  }
  listeners.forEach((l) => l());
}

/** What was read, whole: anything missing from it is as if there were none. */
function whole(read: Partial<Organise> | null | undefined): Organise {
  const list = <T,>(value: T[] | undefined): T[] => (Array.isArray(value) ? value : []);
  return read && typeof read === 'object' ? { labels: list(read.labels), collections: list(read.collections), tags: list(read.tags), members: list(read.members) } : EMPTY;
}

function readWeb(): Organise {
  try {
    return whole(JSON.parse(window.localStorage.getItem(WEB_KEY) ?? 'null') as Partial<Organise> | null);
  } catch {
    return EMPTY;
  }
}

const read = () => (isDesktop() ? invoke<Organise>('organise_list').then(whole) : Promise.resolve(readWeb()));

export function loadOrganise(): Promise<void> {
  loading ??= read().then(
    (all) => {
      kept = all;
      snapshot = index(kept);
      listeners.forEach((l) => l());
    },
    () => {},
  );
  return loading;
}

/** Everything organised; read the first time something shows it. */
export function useOrganise(): Organised {
  useEffect(() => void loadOrganise(), []);
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => snapshot,
  );
}

/** What is kept changed behind this store's back (labels were hidden or shown again): read it again. */
export function reloadOrganise(): Promise<void> {
  loading = null;
  return loadOrganise();
}

/** For tests: forget everything. */
export function resetOrganise(): void {
  kept = EMPTY;
  snapshot = index(kept);
  loading = null;
}

/**
 * Keeps a change the desktop app must also keep: shown at once, and what is really kept is read again when it failed.
 * Every change first waits for what is kept to be read (`loadOrganise`): one made while that was on its way would be
 * lost when it arrived.
 */
async function change(next: Organise, cmd: string, args: Record<string, unknown>): Promise<void> {
  put(next);
  if (!isDesktop()) return;
  try {
    await invoke<unknown>(cmd, args);
  } catch (e) {
    put(await read().catch(() => kept));
    throw e;
  }
}

/** The names a title may be organised by: a film by any of its files (the best one, which names it, can change). */
export const itemsOf = (t: OrgTitle): WatchItem[] => (t.series ? [{ kind: 'series', key: seriesKey(t.series) }] : filmKeys(t.video).map((key) => ({ kind: 'film', key })));
/** The one a title takes something by. */
const itemOf = (t: OrgTitle): WatchItem => itemsOf(t)[0];

const az = byName((name: string) => name);

/** A title's labels, by name. */
export function labelsOf(org: Organised, title: OrgTitle): string[] {
  return [...new Set(itemsOf(title).flatMap((i) => org.labelsBy.get(idOf(i)) ?? []))].sort(az);
}

/** The collections a title is in, by name. */
export function collectionsOf(org: Organised, title: OrgTitle): Collection[] {
  const ids = new Set(itemsOf(title).flatMap((i) => org.collectionsBy.get(idOf(i)) ?? []));
  return org.collections.filter((c) => ids.has(c.id)).sort(byName((c: Collection) => c.name));
}

export const hasLabel = (org: Organised, title: OrgTitle, name: string) => itemsOf(title).some((i) => org.labelsBy.get(idOf(i))?.some((l) => fold(l) === fold(name)));
export const inCollection = (org: Organised, title: OrgTitle, id: number) => itemsOf(title).some((i) => org.collectionsBy.get(idOf(i))?.includes(id));

/** Whether all, some or none of several titles have something: a picker's tick, part-way for some. */
export function stateAcross<T>(titles: readonly T[], has: (title: T) => boolean): boolean | 'mixed' {
  const count = titles.filter(has).length;
  return count === 0 ? false : count === titles.length ? true : 'mixed';
}

/** The label of this name there is, whatever its letters' case. */
const known = (org: Organise, name: string) => org.labels.find((l) => fold(l.name) === fold(name));

/** Gives titles a label, or takes it from them. A label that is new is made, named as it was typed. */
export async function setLabel(titles: readonly OrgTitle[], name: string, on: boolean): Promise<void> {
  await loadOrganise();
  const typed = tidyName(name);
  if (!typed) return;
  const label = known(kept, typed)?.name ?? typed;
  const at = now();
  // Taken from whichever of a film's files has it; given by the one that names the film.
  const items = on ? titles.filter((t) => !hasLabel(snapshot, t, label)).map(itemOf) : titles.flatMap(itemsOf);
  const ids = new Set(items.map(idOf));
  const labels = on
    ? known(kept, label)
      ? kept.labels.map((l) => (l.name === label && items.length > 0 ? { ...l, usedAt: at } : l))
      : [...kept.labels, { name: label, createdAt: at, usedAt: at }].sort(byName((l: Label) => l.name))
    : kept.labels;
  const tags = on ? [...kept.tags, ...items.map((i) => ({ ...i, label }))] : kept.tags.filter((t) => !(ids.has(idOf(t)) && fold(t.label) === fold(label)));
  await change({ ...kept, labels, tags }, 'label_set', { items, name: label, on });
}

export const createLabel = (name: string) => setLabel([], name, true);

/** Another name for a label, on every title that has it. Throws when another label has that name. */
export async function renameLabel(name: string, to: string): Promise<void> {
  await loadOrganise();
  const next = tidyName(to);
  if (!next) return;
  const other = known(kept, next);
  if (other && fold(other.name) !== fold(name)) throw new Error('taken');
  await change(
    {
      ...kept,
      labels: kept.labels.map((l) => (fold(l.name) === fold(name) ? { ...l, name: next } : l)).sort(byName((l: Label) => l.name)),
      tags: kept.tags.map((t) => (fold(t.label) === fold(name) ? { ...t, label: next } : t)),
    },
    'label_rename',
    { name, to: next },
  );
}

export async function deleteLabel(name: string): Promise<void> {
  await loadOrganise();
  await change({ ...kept, labels: kept.labels.filter((l) => fold(l.name) !== fold(name)), tags: kept.tags.filter((t) => fold(t.label) !== fold(name)) }, 'label_delete', { name });
}

const byCollection = byName((c: Collection) => c.name);

/** A new collection. Throws when one has that name already. */
export async function createCollection(name: string): Promise<Collection> {
  await loadOrganise();
  const typed = tidyName(name);
  if (!typed) throw new Error('unnamed');
  if (kept.collections.some((c) => fold(c.name) === fold(typed))) throw new Error('taken');
  const at = now();
  const made = isDesktop()
    ? await invoke<Collection>('collection_create', { name: typed })
    : { id: kept.collections.reduce((most, c) => Math.max(most, c.id), 0) + 1, name: typed, pinned: false, createdAt: at, usedAt: at };
  put({ ...kept, collections: [...kept.collections, made].sort(byCollection) });
  return made;
}

/** A collection's name, or whether it is pinned. Throws when another collection has that name. */
export async function updateCollection(id: number, to: { name?: string; pinned?: boolean }): Promise<void> {
  await loadOrganise();
  const before = kept.collections.find((c) => c.id === id);
  if (!before) return;
  const after = { ...before, name: tidyName(to.name ?? before.name) || before.name, pinned: to.pinned ?? before.pinned };
  if (kept.collections.some((c) => c.id !== id && fold(c.name) === fold(after.name))) throw new Error('taken');
  await change({ ...kept, collections: kept.collections.map((c) => (c.id === id ? after : c)).sort(byCollection) }, 'collection_update', { id, name: after.name, pinned: after.pinned });
}

export async function deleteCollection(id: number): Promise<void> {
  await loadOrganise();
  await change({ ...kept, collections: kept.collections.filter((c) => c.id !== id), members: kept.members.filter((m) => m.collection !== id) }, 'collection_delete', { id });
}

/** Puts titles in a collection, or takes them out of it. */
export async function setInCollection(titles: readonly OrgTitle[], id: number, on: boolean): Promise<void> {
  await loadOrganise();
  const at = now();
  const items = on ? titles.filter((t) => !inCollection(snapshot, t, id)).map(itemOf) : titles.flatMap(itemsOf);
  const ids = new Set(items.map(idOf));
  const members = on ? [...kept.members, ...items.map((i) => ({ ...i, collection: id, addedAt: at }))] : kept.members.filter((m) => !(m.collection === id && ids.has(idOf(m))));
  const collections = on && items.length > 0 ? kept.collections.map((c) => (c.id === id ? { ...c, usedAt: at } : c)) : kept.collections;
  await change({ ...kept, collections, members }, 'collection_set', { id, items, on });
}

/** The few used last, the latest first: what a picker lists before the rest. */
export function recentOf<T extends { usedAt: number }>(all: readonly T[], few = 4): T[] {
  return [...all].sort((a, b) => b.usedAt - a.usedAt).slice(0, few);
}

/** The library's titles that have a label, or are in a collection: each on its shelf, in the shelf's order. */
export function titlesWith(org: Organised, shelves: Shelves, by: { label: string } | { collection: number }): Shelves {
  const has = (t: OrgTitle) => ('label' in by ? hasLabel(org, t, by.label) : inCollection(org, t, by.collection));
  return { films: shelves.films.filter((video) => has({ video })), clips: shelves.clips.filter((video) => has({ video })), verticals: shelves.verticals.filter((video) => has({ video })), series: shelves.series.filter((series) => has({ series })) };
}

/** How many titles of the library a label has, and each collection holds. */
export function countsOf(org: Organised, shelves: Shelves): { labels: ReadonlyMap<string, number>; collections: ReadonlyMap<number, number> } {
  const [labels, collections] = [new Map<string, number>(), new Map<number, number>()];
  const titles: OrgTitle[] = [...shelves.films.map((video) => ({ video })), ...shelves.clips.map((video) => ({ video })), ...shelves.verticals.map((video) => ({ video })), ...shelves.series.map((series) => ({ series }))];
  for (const t of titles) {
    for (const l of labelsOf(org, t)) labels.set(l, (labels.get(l) ?? 0) + 1);
    for (const c of collectionsOf(org, t)) collections.set(c.id, (collections.get(c.id) ?? 0) + 1);
  }
  return { labels, collections };
}
