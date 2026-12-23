/**
 * Looking titles up online (the desktop app's `online_work.rs`): what is switched on, and the few things a person
 * can do about it. Nothing here asks the internet: the desktop app does, with a key that stays in the system's
 * keychain. The window only ever learns whether a key is saved.
 */
import { useEffect, useState, useSyncExternalStore } from 'react';
import { isDesktop } from '@pastel-studio/desktop';
import { useLibraryVersion } from './library';

/** A library folder's own switch. */
export interface PlaceSwitch {
  id: number;
  path: string;
  enabled: boolean;
}

export interface OnlineStatus {
  tmdbKey: boolean;
  omdbKey: boolean;
  /** "en-US", "es-ES"… */
  language: string;
  places: PlaceSwitch[];
  matched: number;
  unmatched: number;
  /** How many want a person's look: no match, or an unsure one. */
  look: number;
  waiting: number;
  /** Why lookups stopped: the key was refused, there is no connection, or TMDB has a fault. */
  trouble: 'key' | 'offline' | 'service' | null;
  /** Covers of albums that have none are looked for at MusicBrainz (no key needed). */
  albumCovers: boolean;
  /** Albums looked up at MusicBrainz (no key needed). */
  music: MusicStatus;
}

/** The "Music" group of Settings → Online. */
export interface MusicStatus {
  /** "Look up my music" is on. */
  on: boolean;
  /** The folders that hold songs, each with its own switch. */
  places: PlaceSwitch[];
  matched: number;
  unmatched: number;
  /** How many albums want a person's look. */
  look: number;
  /** How many artists were found, and how many want a look (missing before Round U). */
  artists?: number;
  artistLook?: number;
  waiting: number;
  /** Why lookups stopped: there is no connection, or MusicBrainz has a fault. */
  trouble: 'offline' | 'service' | null;
}

/** One of TMDB's answers to a search. */
export interface Candidate {
  id: number;
  title: string;
  originalTitle: string;
  year: number | null;
  overview: string;
  /** TMDB's name for its poster (`posterOf`). */
  posterPath: string | null;
}

/** A page of what a search found. */
export interface Found {
  results: Candidate[];
  page: number;
  pages: number;
  total: number;
  /** Nothing is from the year asked for: these are from any year. */
  anyYear: boolean;
  /** What was pasted is a title of the other kind (a series, for a film). */
  otherKind: boolean;
}

export type Service = 'tmdb' | 'omdb';
export type TitleKind = 'movie' | 'show';

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

let status: OnlineStatus | null = null;
let asked = false;
const listeners = new Set<() => void>();

function keep(next: OnlineStatus): OnlineStatus {
  status = next;
  listeners.forEach((l) => l());
  return next;
}

/** Reads the status again (lookups move on by themselves). */
export function refreshOnline(): Promise<OnlineStatus | null> {
  if (!isDesktop()) return Promise.resolve(null);
  asked = true;
  return invoke<OnlineStatus>('online_status').then(keep, () => status);
}

/** The status, read once when something first needs it; `null` in a browser and until it is read. */
export function useOnline(needed = true): OnlineStatus | null {
  useEffect(() => {
    if (needed && !asked) void refreshOnline();
  }, [needed]);
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => status,
  );
}

/** Saves a key once its service accepted it; `null` takes it away. Rejects with "key-refused" for a wrong key. */
export const setKey = (service: Service, key: string | null) => invoke<OnlineStatus>('online_set_key', { service, key }).then(keep);
export const setPlace = (placeId: number, enabled: boolean) => invoke<OnlineStatus>('online_set_place', { placeId, enabled }).then(keep);
export const setLanguage = (language: string) => invoke<OnlineStatus>('online_set_language', { language }).then(keep);
export const lookUpNow = () => invoke<OnlineStatus>('online_lookup_now').then(keep);
export const setAlbumCovers = (on: boolean) => invoke<boolean>('online_set_album_covers', { on }).then(() => refreshOnline());
/** "Look up my music", a music folder's own switch, and "Look up now" for albums. */
export const setMusic = (on: boolean) => invoke<OnlineStatus>('music_set', { on }).then(keep);
export const setMusicPlace = (placeId: number, enabled: boolean) => invoke<OnlineStatus>('music_set_place', { placeId, enabled }).then(keep);
export const lookUpMusicNow = () => invoke<OnlineStatus>('music_lookup_now').then(keep);

/** Searches by name (a year beside it helps), or by an IMDb or TMDB address or number. `year` keeps only that year. */
export const searchTitles = (kind: TitleKind, query: string, year: number | null = null, page = 1) => invoke<Found>('online_search', { kind, query, year, page });

const posters = new Map<string, Promise<string | undefined>>();

/** The small poster of one of a search's answers, asked for once; nothing when it has none. */
export function posterOf(path: string | null): Promise<string | undefined> {
  if (!path) return Promise.resolve(undefined);
  if (!posters.has(path)) posters.set(path, invoke<string | null>('online_poster', { path }).then((p) => p ?? undefined, () => undefined));
  return posters.get(path)!;
}

/** The person's own answer: a film by its file's path or a series by its key is this TMDB title, or has no match (`null`). */
export const setMatch = (kind: TitleKind, key: string, tmdbId: number | null) =>
  invoke<void>('online_set_match', { kind, key, external: tmdbId == null ? null : `tmdb:${tmdbId}` });

/** A title that wants a person's look. */
export interface Look {
  kind: TitleKind;
  /** A film's file's path, or a series' key. */
  key: string;
  name: string;
  /** What it was taken for; nothing when nothing was found. */
  found: string | null;
  year: number | null;
  poster: string | null;
  reasons: string[];
}

export const lookList = () => invoke<Look[]>('look_list');
/** It is right as it is, or has no match and needs none. */
export const lookOk = (kind: TitleKind, key: string) => invoke<void>('look_ok', { kind, key }).then(() => refreshOnline());
/** Asks TMDB again about one title. */
export const refreshTitle = (kind: TitleKind, key: string) => invoke<void>('title_refresh', { kind, key });

export interface Credit {
  /** TMDB's number of the person. */
  id: number;
  name: string;
  role: string | null;
  /** Their face (a picture's hash), once it was fetched. */
  face: string | null;
}

/** What is known of one title, beyond its tile. */
export interface TitleInfo {
  tagline: string | null;
  certification: string | null;
  originalTitle: string | null;
  status: string | null;
  cast: Credit[];
  crew: Credit[];
  studios: string[];
  saga: string | null;
  /** Films of the library in the same saga, and titles of it like this one: videos' ids, or series' keys. */
  inSaga: string[];
  similar: string[];
  /** Its name as it is drawn, and where that can be seen; a large backdrop, which belongs to TMDB's usual one. */
  logo: string | null;
  logoTone: 'light' | 'dark' | 'mixed' | null;
  /** The logo is one the person picked themselves (Choose pictures): it shows even over a name of their own. */
  logoOwn?: boolean;
  backdrop: string | null;
  backdropOf: string | null;
  look: boolean;
  reasons: string[];
}

/** Someone of a cast or crew, and the library's titles they are in: videos' ids, and series' keys. */
export interface PersonInfo {
  id: number;
  name: string;
  face: string | null;
  /** What they did in these: "cast", "Director"… */
  parts: string[];
  films: string[];
  series: string[];
}

/** A title someone is known for. */
export interface Known {
  kind: 'movie' | 'tv';
  id: number;
  title: string;
  year: number | null;
  part: string | null;
  posterPath: string | null;
  /** The library's: a video's id or a series' key. */
  owned: string | null;
}

/** A few words about someone. */
export interface About {
  name: string;
  biography: string | null;
  /** "1930-05-31". */
  born: string | null;
  died: string | null;
  birthplace: string | null;
  department: string | null;
  photo: string | null;
  known: Known[];
}

export const personInfo = (id: number) => invoke<PersonInfo | null>('person_get', { id });
export const personAbout = (id: number) => invoke<About | null>('person_about', { id });

const NOBODY: PersonInfo[] = [];

/** The library's people whose name has what was typed, a moment after the typing stops. */
export function usePeople(query: string): PersonInfo[] {
  const [found, setFound] = useState<{ query: string; people: PersonInfo[] }>({ query: '', people: NOBODY });
  const asked = query.trim();
  // Faces that were not here yet are fetched, and come a moment later.
  const pictures = useArts();
  useEffect(() => {
    if (asked.length < 2 || !isDesktop()) return;
    let alive = true;
    const id = window.setTimeout(() => {
      void invoke<PersonInfo[]>('people_find', { query: asked }).then((people) => alive && setFound({ query: asked, people }), () => {});
    }, 150);
    return () => {
      alive = false;
      window.clearTimeout(id);
    };
  }, [asked, pictures]);
  // Those of the words before stay until the new ones are there; an empty search finds nobody.
  return asked.length < 2 ? NOBODY : found.people;
}

/** Counts the pictures that came for what is open (a logo, faces): what shows them reads again. */
let arts = 0;
const artListeners = new Set<() => void>();
let hearing = false;
function useArts(): number {
  useEffect(() => {
    if (hearing || !isDesktop()) return;
    hearing = true;
    void import('@tauri-apps/api/event').then(({ listen }) =>
      listen('library://art', () => {
        arts += 1;
        artListeners.forEach((l) => l());
      }),
    );
  }, []);
  return useSyncExternalStore(
    (l) => {
      artListeners.add(l);
      return () => artListeners.delete(l);
    },
    () => arts,
  );
}

/** What is known of a title; read again when the library changes (a logo or words picked in Edit details too), and when pictures of it came. `null` while it is read and when nothing is known. */
export function useTitleInfo(kind: TitleKind, key: string | undefined, stamp: unknown): TitleInfo | null {
  const [info, setInfo] = useState<TitleInfo | null>(null);
  const pictures = useArts();
  const changes = useLibraryVersion();
  useEffect(() => {
    if (!key || !isDesktop()) return;
    let alive = true;
    void invoke<TitleInfo | null>('title_get', { kind, key }).then((i) => alive && setInfo(i), () => {});
    return () => {
      alive = false;
    };
  }, [kind, key, stamp, pictures, changes]);
  return info;
}

/** What is known of one episode beyond its row: when it aired, who is in it, who made it. */
export interface EpisodeInfo {
  /** "2017-12-01". */
  airDate: string | null;
  guests: Credit[];
  /** Its director and writers. */
  crew: Credit[];
  seasonName: string | null;
}

/** An episode's facts for its page (`path` is its file's); nothing for a series TMDB doesn't know, or outside the desktop app. */
export function useEpisodeInfo(path: string | undefined, stamp: unknown): EpisodeInfo | null {
  const [info, setInfo] = useState<EpisodeInfo | null>(null);
  const pictures = useArts();
  const changes = useLibraryVersion();
  useEffect(() => {
    if (!path || !isDesktop()) return;
    let alive = true;
    void invoke<EpisodeInfo | null>('episode_get', { path }).then((i) => alive && setInfo(i), () => {});
    return () => {
      alive = false;
    };
  }, [path, stamp, pictures, changes]);
  return info;
}

/** For tests. */
export function resetOnline(next: OnlineStatus | null = null): void {
  status = next;
  asked = next !== null;
  listeners.forEach((l) => l());
}
