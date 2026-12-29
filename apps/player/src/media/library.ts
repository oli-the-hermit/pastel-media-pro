/**
 * The library: in the desktop app, what the import put in `library.db` (Rust `library.rs`, `import.rs`); in the web
 * build, what its host sends (`host/host.ts`); on the dev server, its test folder (`apps/player/test-media.ts`, the
 * same grouping, files as URLs). It is read the first time a page needs it, never at launch, so opening a file stays
 * instant (D16), and again after an import, a rescan or a removed folder changes it.
 */
import { useEffect, useState, useSyncExternalStore } from 'react';
import type { Album, Track } from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { artAddress, fetchHostCover, fetchHostLibrary, isWebHost } from '../host/host';
import { perf } from '../perf';
import { strings } from '../strings';
import { tileStepNow, useTileStep } from './pictureStep';
import { keepSame } from './steady';

export interface LibTrack {
  id: string;
  title: string;
  artist: string;
  album: string;
  number: number | null;
  disc: number | null;
  year: number | null;
  /** Seconds. */
  duration: number;
  /** A file path in the desktop app, a URL in the browser. */
  path: string;
  /** The file has tags but no audio the engine can read. */
  unplayable: boolean;
  /** When it joined the library, in seconds since 1970; 0 or absent for a file that isn't in it. */
  addedAt?: number;
  /** The file isn't where the library has it ("Can't find this file"). */
  missing?: boolean;
  /** Its audio's bitrate in kbit/s; absent when not known. */
  kbps?: number;
  /** It keeps every bit (FLAC, WAV, Apple Lossless…). */
  lossless?: boolean;
  /** The song is in the library more than once and this is not the copy that shows and plays: the id of the one that is. */
  copyOf?: string;
  /** How many other copies of it the library holds. */
  copies?: number;
}

export interface LibAlbum {
  id: string;
  /** What it is looked up by (`musicLookup.ts`): unlike `id`, the same at every start. Only the desktop app tells it. */
  key?: string;
  title: string;
  artist: string;
  year: number | null;
  /** Its songs that show, in order: one of each. */
  trackIds: string[];
  /** How many songs the album has, when that is known: more than are here for an album that is not whole. */
  total?: number | null;
  /** What it is called by itself, when the person gave it another name (Edit details). */
  said?: { title: string; artist: string };
  /** Its discs' own names, by their number ("Paris 1937"), of those that have one. */
  discNames?: Record<number, string>;
  /** In the browser: the cover's URL on the dev server. */
  cover?: string;
}

export interface LibVideo {
  id: string;
  title: string;
  year: number | null;
  season: number | null;
  episode: number | null;
  /** The last episode of a file that holds several. */
  lastEpisode?: number | null;
  /** An episode's own title, when its file name gives one. */
  episodeTitle: string | null;
  fileName: string;
  path: string;
  /** Seconds, from the quick probe; absent in the browser. */
  duration?: number | null;
  width?: number | null;
  height?: number | null;
  /** From a `.nfo` or a sidecar beside the file. */
  overview?: string | null;
  genres?: string[];
  /** What it is grouped by (the desktop app's `categories.rs`): "anime", "drama"… */
  categories?: string[];
  /** Its age rating, as TMDB has it for the country of the app's language ("R", "12"), or the person's own. */
  certification?: string | null;
  /** Not for every eye: the person said so, or TMDB's adult mark or its age rating does (`privacy.rs`). */
  nsfw?: boolean;
  /** The saga a film is of (TMDB's): its number and name. */
  saga?: LibSaga | null;
  /** Its name where it was made, when that is another than its title. */
  originalTitle?: string | null;
  /** Images in the library's cache (`usePoster`): the art beside the file, or for a backdrop that has none, a frame of the video. */
  poster?: string | null;
  backdrop?: string | null;
  /** One frame of the video, small: an episode's picture. Made by the desktop app, behind everything else. */
  still?: string | null;
  /** Out of ten, and whose it is: "IMDb", "TMDB", or nothing for one from a `.nfo`. */
  rating?: number | null;
  ratingSource?: string | null;
  /** TMDB knows this title (found by itself, or picked by the person). */
  matched?: boolean;
  /** When it joined the library, in seconds since 1970; 0 or absent for a file that isn't in it. */
  addedAt?: number;
  /** When the file itself was last changed, in seconds since 1970; 0 or absent when it is not known. */
  modified?: number;
  /** The file isn't where the library has it ("Can't find this file"). */
  missing?: boolean;
  /** In bytes; 0 when it is not known. */
  size?: number;
  /** "HDR10" or "HLG", and the most channels of its audio ("5.1"): read in the background. */
  hdr?: string | null;
  channels?: string | null;
  /** The languages of its audio and of its subtitles, as the file says them: "eng,jpn". */
  audio?: string | null;
  subtitles?: string | null;
  /** "film" or "clip": the shelf it is on, as the desktop app says (clips.rs has the one rule); without it, its length says it. */
  shelf?: 'film' | 'clip' | null;
  /** A clip's kind, when the app is sure of it or the person said it. */
  clipKind?: ClipKind | null;
  /** What yt-dlp wrote of a video it downloaded: who put it online, the day ("2024-03-09"), the page it is from, a music video's artist. */
  channel?: string | null;
  uploaded?: string | null;
  url?: string | null;
  artist?: string | null;
  /** A film's extras (its trailer, a making-of): files of the library shown with the film, not on a shelf. */
  extras?: LibVideo[];
  /** What an extra is. */
  extraKind?: ExtraKind | null;
  /** The person said what this file is. */
  marked?: boolean;
  /** The files of one film, the best first, when there are several (this one among them). */
  versions?: LibVersion[];
  /**
   * The files of a film that is in several (CD 1, CD 2), in the order they play. This one is then the first of them,
   * with the length and the size of them all.
   */
  parts?: LibPart[];
  /** Which of its film's parts this is, from 0, when it is one of them as it plays (parts.ts `asPart`). */
  part?: { index: number; of: number };
  /** Its name and year from before the person's own: what it is still looked for by. */
  said?: Said | null;
}

export type ClipKind = 'music' | 'web' | 'home' | 'short';
export type ExtraKind = 'trailer' | 'featurette' | 'behind' | 'deleted' | 'interview' | 'sample' | 'other';

/** A saga of films, as TMDB has it. */
export interface LibSaga {
  id: number;
  name: string;
}

/** One file of a film that is in several. */
export interface LibPart {
  id: string;
  path: string;
  fileName: string;
  duration: number | null;
  size: number;
  missing: boolean;
}

/** One copy of a film that has several. */
export interface LibVersion {
  id: string;
  path: string;
  fileName: string;
  duration: number | null;
  width: number | null;
  height: number | null;
  size: number;
  hdr?: string | null;
  channels?: string | null;
  audio?: string | null;
  subtitles?: string | null;
  missing: boolean;
  /** What the person calls it. */
  label?: string | null;
  /** What its name says it is ("Director's cut"), when it does. */
  edition: string | null;
  /** Its files, when this copy is in several: as `LibVideo.parts`. */
  parts?: LibPart[];
  /** It is with the film by its name alone and much shorter than it: it may be something else (an episode). */
  doubt?: boolean;
}

/** What a title was called before the person gave it a name or a year of their own (Edit details). */
export interface Said {
  title: string;
  year: number | null;
}

export interface LibSeries {
  id: string;
  /** What its episodes are grouped under: the same from one reading of the library to the next, unlike `id`. */
  key?: string;
  title: string;
  poster?: string | null;
  /** The art in its folder, or else a frame of one of its episodes. */
  backdrop?: string | null;
  /** From `tvshow.nfo` in its folder. */
  year?: number | null;
  overview?: string | null;
  genres?: string[];
  /** What it is grouped by, as a film is. */
  categories?: string[];
  /** Its age rating, as a film's. */
  certification?: string | null;
  /** Not for every eye, as a film. */
  nsfw?: boolean;
  /** Its name where it was made, as a film's. */
  originalTitle?: string | null;
  rating?: number | null;
  ratingSource?: string | null;
  /** TMDB knows this series. */
  matched?: boolean;
  /** Its name and year from before the person's own: what it is still looked for by. */
  said?: Said | null;
  episodes: LibVideo[];
  /** The series' extras (a trailer, a making-of): files the person said are its, shown on its page. */
  extras?: LibVideo[];
}

export interface Library {
  /** The folders it comes from; empty when there are none (files can still be added on their own). */
  roots: string[];
  tracks: LibTrack[];
  albums: LibAlbum[];
  movies: LibVideo[];
  series: LibSeries[];
  scanMs: number;
}

export const EMPTY_LIBRARY: Library = { roots: [], tracks: [], albums: [], movies: [], series: [], scanMs: 0 };

/** Nothing in it, and no folder to read: the media pages ask for one. */
export const isEmptyLibrary = (l: Library) => l.roots.length === 0 && l.tracks.length === 0 && l.movies.length === 0 && l.series.length === 0;

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

/** Whether the dev server has a test library for the browser (set by apps/player/test-media.ts). */
const WEB_TEST_MEDIA = !!import.meta.env.VITE_TEST_MEDIA;

const webCovers = new Map<string, string>();

async function fetchWebLibrary(): Promise<Library> {
  const res = await fetch('/__test-media/library.json');
  if (!res.ok) return EMPTY_LIBRARY;
  const lib = (await res.json()) as Library;
  for (const a of lib.albums) if (a.cover) webCovers.set(a.id, a.cover);
  return lib;
}

/** The web build's library; empty when the session is gone (the log-in page is already on its way back). */
async function fetchFromHost(): Promise<Library> {
  const lib = (await fetchHostLibrary()) as Library | undefined;
  // The host may number its albums anew: each cover is asked for again.
  covers.clear();
  coverUrls.clear();
  return lib ?? EMPTY_LIBRARY;
}

// The library is read again after it changes: every hook that shows it follows.
let version = 0;
const changed = new Set<() => void>();

/** The library changed (an import, a rescan, a removed folder): pages that show it read it again. */
export function libraryChanged() {
  version += 1;
  covers.clear();
  coverUrls.clear();
  changed.forEach((l) => l());
}

/**
 * Counts the library's changes. What a title's page reads beside its tile (a logo, a tagline the person wrote) is
 * read again on each: the title's own object stays the same when its tile did not change (`keepSame`).
 */
export function useLibraryVersion(): number {
  return useSyncExternalStore(
    (l) => {
      changed.add(l);
      return () => changed.delete(l);
    },
    () => version,
  );
}

/**
 * The library, read the first time `needed` is true (a page that shows it opened) and again whenever the folders
 * change; `null` until it has been read once.
 */
export function useLibrary(needed: boolean): Library | null {
  const source = isDesktop() ? 'desktop' : isWebHost() ? 'host' : WEB_TEST_MEDIA ? 'web' : 'none';
  const [library, setLibrary] = useState<Library | null>(source === 'none' ? EMPTY_LIBRARY : null);
  const [asked, setAsked] = useState(false);
  const [seen, setSeen] = useState(version);
  if (needed && !asked) setAsked(true);
  useEffect(() => {
    const follow = () => setSeen(version);
    changed.add(follow);
    return () => {
      changed.delete(follow);
    };
  }, []);
  useEffect(() => {
    if (!asked) return;
    let alive = true;
    // What did not change keeps the object it had (`keepSame`): a tile of a title that is as it was is not drawn again.
    const show = (l: Library) => {
      if (!alive) return;
      setLibrary((before) => (before ? { ...keepSame(before, l) } : l));
      libraryRead();
    };
    // Read again after a change, what is on screen stays until the new library arrives: a title page left open
    // is still there when a video ends, and nothing flashes back to "Reading your library…".
    if (source === 'desktop') {
      const asked = performance.now();
      invoke<Library>('library_get').then(
        (l) => {
          perf.libraryRead(performance.now() - asked, () => JSON.stringify(l).length);
          show(l);
        },
        () => show(EMPTY_LIBRARY),
      );
    }
    else if (source === 'web') fetchWebLibrary().then(show, () => show(EMPTY_LIBRARY));
    else if (source === 'host') fetchFromHost().then(show, () => show(EMPTY_LIBRARY));
    else setLibrary(EMPTY_LIBRARY);
    return () => {
      alive = false;
    };
  }, [asked, source, seen]);
  return library;
}

/** How often the library changed: for what is read beside it (the removed files) and must be read again then. */
export function useLibraryChanges(): number {
  const [seen, setSeen] = useState(version);
  useEffect(() => {
    const follow = () => setSeen(version);
    changed.add(follow);
    return () => {
      changed.delete(follow);
    };
  }, []);
  return seen;
}

let reads = 0;
const readListeners = new Set<() => void>();
const followReads = (listener: () => void) => {
  readListeners.add(listener);
  return () => readListeners.delete(listener);
};
const readsNow = () => reads;

/** The library that was asked for after a change has arrived. */
function libraryRead() {
  reads += 1;
  readListeners.forEach((l) => l());
}

/**
 * How often the library arrived, read again: for what the app can only answer once it has the new library in hand
 * (an album's cover, which it finds by the album's names). `useLibraryChanges` is earlier: the change was only said.
 */
export function useLibraryReads(): number {
  return useSyncExternalStore(followReads, readsNow, readsNow);
}

/** Whether this build can add folders: the desktop app. */
export const canAddFolders = () => isDesktop();

/** Whether there is a picture cache to ask: the desktop app's own, or the host's in the web build. */
const hasPictures = () => isDesktop() || isWebHost();

const covers = new Map<string, Promise<string | undefined>>();
/** The covers already asked for, by album: a tile that is drawn again has its cover at once. */
const coverUrls = new Map<string, string>();
/** Grows when every cover must be asked for again (`coversCleared`); the hooks that show covers follow it. */
let coversAsked = 0;
const coverListeners = new Set<() => void>();
const followCovers = (listener: () => void) => {
  coverListeners.add(listener);
  return () => coverListeners.delete(listener);
};
const coversAskedNow = () => coversAsked;

/**
 * The app's picture cache was cleared: a cover found online is gone with it. Every album on screen asks for its
 * cover again (an album's own cover is still there and is answered at once; one that was found online is looked for again).
 */
export function coversCleared(): void {
  covers.clear();
  coverUrls.clear();
  coversAsked += 1;
  coverListeners.forEach((l) => l());
}

/**
 * An album's cover from the desktop app or the host, asked for once per album: it says which picture of its cache it
 * is (the app makes the cover the first time, and keeps it), and the picture comes as a poster does, whole (500 points).
 */
function loadCover(albumId: string): Promise<string | undefined> {
  if (!covers.has(albumId)) {
    const named = isWebHost() ? fetchHostCover(albumId) : invoke<string | null>('library_cover', { albumId });
    const asked = named.then(
      (hash) => (hash ? loadImage(hash, 'full') : undefined),
      () => {
        // The host couldn't be asked (a connection lost, a session ended): another time it may answer.
        if (isWebHost()) covers.delete(albumId);
        return undefined;
      },
    );
    covers.set(albumId, asked);
    // Kept only while it is this album's: the library read again may number its albums anew.
    void asked.then((url) => url && covers.get(albumId) === asked && coverUrls.set(albumId, url));
  }
  return covers.get(albumId)!;
}

/**
 * An album's cover: its address in the desktop app's or the host's picture cache (asked for once per album), or the
 * dev server's URL.
 * `again` is for the one page that stays open on an album (`useLibraryReads`): a cover found while it is open is
 * asked for once the library was read again. The tiles don't follow it: they are many, and are drawn again anyway.
 */
export function useCover(albumId: string, again = 0): string | undefined {
  const [cover, setCover] = useState<string | undefined>(() => (hasPictures() ? coverUrls.get(albumId) : undefined));
  const asked = useSyncExternalStore(followCovers, coversAskedNow, coversAskedNow);
  useEffect(() => {
    if (!hasPictures()) {
      setCover(webCovers.get(albumId));
      return;
    }
    // Nothing to show a cover of (the songs without an album)
    if (!albumId) {
      setCover(undefined);
      return;
    }
    let alive = true;
    void loadCover(albumId).then((c) => alive && setCover(c));
    return () => {
      alive = false;
    };
  }, [albumId, asked, again]);
  return cover;
}

/** Several albums' covers at once (a playlist's songs come from many albums), by album id; only the ones that have one. */
export function useCovers(albumIds: readonly string[]): Record<string, string> {
  const [urls, setUrls] = useState<Record<string, string>>({});
  const wanted = albumIds.join('|');
  const asked = useSyncExternalStore(followCovers, coversAskedNow, coversAskedNow);
  useEffect(() => {
    const ids = wanted ? wanted.split('|') : [];
    if (!hasPictures()) {
      setUrls(Object.fromEntries(ids.flatMap((id) => (webCovers.has(id) ? [[id, webCovers.get(id)!]] : []))));
      return;
    }
    let alive = true;
    for (const id of ids) {
      void loadCover(id).then((c) => alive && c && setUrls((known) => (known[id] === c ? known : { ...known, [id]: c })));
    }
    return () => {
      alive = false;
    };
  }, [wanted, asked]);
  return urls;
}

/** A picture as a tile shows it (its small copy, or the medium one on a TV: `pictureStep.ts`), or whole. */
export type PictureSize = 'tile' | 'full';

/**
 * Whether the app's own address for pictures reaches the window: asked once, with a picture of one point. Where it
 * doesn't, pictures come as data, as they did before.
 */
let addressed: boolean | undefined;
let asking: Promise<boolean> | undefined;

function address(name: string): string {
  // As Tauri makes the address of a protocol of the app's own (the browser bridge has its own way).
  const internals = (window as unknown as { __TAURI_INTERNALS__?: { convertFileSrc?: (path: string, protocol?: string) => string } }).__TAURI_INTERNALS__;
  return internals?.convertFileSrc?.(name, 'pmp-art') ?? '';
}

function askAddress(): Promise<boolean> {
  asking ??= new Promise<boolean>((resolve) => {
    const src = address('ping');
    if (!src) return resolve(false);
    const probe = new Image();
    probe.onload = () => resolve(true);
    probe.onerror = () => resolve(false);
    probe.src = src;
  }).then((yes) => (addressed = yes));
  return asking;
}

/**
 * Something else the app answers at its pictures' address (a sheet of a video's small frames: `scrub/<key>/<n>`),
 * where that address reaches the window; nothing where it does not.
 */
export function ownAddress(name: string): Promise<string | undefined> {
  return askAddress().then(
    (yes) => (yes ? address(name) : undefined),
    () => undefined,
  );
}

const nameOf = (hash: string, size: PictureSize) => (size === 'tile' ? `${hash}-${tileStepNow()}` : hash);
const images = new Map<string, Promise<string | undefined>>();

/** A picture of the library's cache: its address, or its data. A hash is its content, so it is asked for once. */
function loadImage(hash: string, size: PictureSize): Promise<string | undefined> {
  const name = nameOf(hash, size);
  if (isWebHost()) return Promise.resolve(artAddress(name));
  if (!images.has(name)) {
    const found = askAddress()
      .then((yes) => (yes ? address(name) : invoke<string | null>('library_image', { hash: name }).then((c) => c ?? undefined)))
      .catch(() => undefined);
    images.set(name, found);
    // One that isn't there now may come (its file is written after its name is known).
    void found.then((url) => !url && images.delete(name));
  }
  return images.get(name)!;
}

/** The address at once, when it is known to work (the host's always is): nothing is drawn empty first. */
const atOnce = (hash: string | null | undefined, size: PictureSize) => {
  if (!hash) return undefined;
  if (isWebHost()) return artAddress(nameOf(hash, size));
  return addressed ? address(nameOf(hash, size)) : undefined;
};

/** A picture from the library's image cache, or nothing. The one shown stays until the next one is there. */
export function usePoster(hash: string | null | undefined, size: PictureSize = 'tile'): string | undefined {
  // A tile's copy is another one on a TV: asked for again when Big Picture is entered or left.
  const step = useTileStep();
  const [url, setUrl] = useState<string | undefined>(() => atOnce(hash, size));
  useEffect(() => {
    if (!hash || !hasPictures()) {
      setUrl(undefined);
      return;
    }
    let alive = true;
    void loadImage(hash, size).then((u) => alive && setUrl(u));
    return () => {
      alive = false;
    };
  }, [hash, size, step]);
  return url;
}

/** Several pictures of the cache at once (Home's banner), in the order asked; nothing where there is none. */
export function usePosters(hashes: readonly (string | null | undefined)[], size: PictureSize = 'full'): (string | undefined)[] {
  const step = useTileStep();
  const [urls, setUrls] = useState<Record<string, string>>({});
  const wanted = hashes.map((h) => h ?? '').join('|');
  useEffect(() => {
    if (!hasPictures()) return;
    let alive = true;
    for (const hash of wanted.split('|')) {
      if (hash) void loadImage(hash, size).then((u) => alive && u && setUrls((known) => (known[hash] === u ? known : { ...known, [hash]: u })));
    }
    return () => {
      alive = false;
    };
  }, [wanted, size, step]);
  return hashes.map((h) => (h ? (urls[h] ?? atOnce(h, size)) : undefined));
}

/**
 * A page shows these videos now (a film, a series' episodes): the desktop app makes the pictures they lack from
 * the videos themselves, before the rest of the library's. `show` is the series' key when its page has no backdrop.
 */
export function wantFrames(paths: string[], show?: string): void {
  if (!isDesktop() || paths.length === 0) return;
  void invoke('frames_want', { paths, show: show ?? null }).catch(() => {});
}

const openedCovers = new Map<string, Promise<string | undefined>>();

/** The cover of a song opened from Windows (`path`; empty for none), read once per file by the desktop app. */
export function useOpenedCover(path: string): string | undefined {
  const [cover, setCover] = useState<string | undefined>();
  useEffect(() => {
    setCover(undefined);
    if (!path || !isDesktop()) return;
    let alive = true;
    if (!openedCovers.has(path)) openedCovers.set(path, invoke<string | null>('open_cover', { path }).then((c) => c ?? undefined, () => undefined));
    void openedCovers.get(path)!.then((c) => alive && setCover(c));
    return () => {
      alive = false;
    };
  }, [path]);
  return cover;
}

export function toTrack(t: LibTrack, cover?: string): Track {
  return {
    id: t.id,
    title: t.unplayable ? `${t.title} ${strings.music.unplayableMark}` : t.title,
    artist: t.artist || strings.music.unknownArtist,
    album: t.album || strings.music.noAlbum,
    duration: Math.round(t.duration),
    number: t.number ?? undefined,
    year: t.year ?? undefined,
    cover,
    // A file that can't be found: its row says so and doesn't play (the window offers to find it).
    unavailable: t.missing ? strings.missing.short : undefined,
  };
}

export function toAlbum(a: LibAlbum, tracks: LibTrack[], cover?: string, more?: Partial<Pick<Album, 'kind' | 'label' | 'releaseDate'>>): Album {
  return {
    id: a.id,
    title: a.title || strings.music.noAlbum,
    artist: a.artist || strings.music.unknownArtist,
    kind: 'Album',
    year: a.year ?? undefined,
    cover,
    // Its discs, each under its heading when there are several (a list of songs from many albums has none).
    tracks: tracks.map((t) => ({ ...toTrack(t, cover), disc: t.disc ?? undefined })),
    discNames: a.discNames,
    // What was found of it online: its kind, its label, the day it first came out.
    ...more,
  };
}
