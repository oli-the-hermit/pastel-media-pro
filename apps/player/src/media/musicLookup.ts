/**
 * Albums looked up at MusicBrainz (the desktop app's `music_work.rs`): what an album's page shows beyond its songs,
 * and the few things a person can do about it. Nothing here asks the internet: the desktop app does, and only while
 * "Look up my music" is on (Settings → Online).
 */
import { useEffect, useState } from 'react';
import { isDesktop } from '@pastel-studio/desktop';
import type { Album } from '@pastel-studio/react';
import { strings } from '../strings';
import { refreshOnline } from './online';

/** What is known of one album beyond its songs. */
export interface AlbumInfo {
  /** "matched", "chosen" (the person's pick), "none", "removed" (they said it has no match) or "failed"; nothing for an album that was not asked about. */
  state: 'matched' | 'chosen' | 'none' | 'removed' | 'failed' | null;
  /** Its match wants a person's look, and why. */
  look: boolean;
  reasons: string[];
  /** What it was taken for, as MusicBrainz names it. */
  found: string | null;
  foundArtist: string | null;
  /** MusicBrainz's id of the album. */
  group: string | null;
  /** "Album", "EP", "Single"…; and "Compilation", "Live", "Soundtrack"… */
  primary: string | null;
  secondary: string[];
  /** When it first came out: "1971-06-22", "1971-06" or "1971". */
  first: string | null;
  /** The files' own label, else the edition's (with its catalogue number). */
  label: string | null;
  catalog: string | null;
  /** The files' own genres; MusicBrainz's only when the files name none. */
  genres: string[];
  genresOnline: boolean;
  /** The edition its songs are taken for, whether the person picked it, and how many songs it holds. */
  edition: string | null;
  editionOwn: boolean;
  editionSongs: number | null;
  /** How many of its songs are here. */
  songs: number;
  /** Its songs here that are on the edition's track list, with what the list says of them (missing before Round T). */
  listed?: Listed[];
  /** The songs of the edition's track list that are not here, in its order (missing before the albums' round). */
  absent?: Absent[];
  /** Albums are looked up, and this one may be. */
  on: boolean;
}

/** A song of the edition's track list that is not in the library. */
export interface Absent {
  disc: number;
  /** Its place on its disc, counted from 1. */
  number: number;
  title: string;
  /** Seconds, when the track list says. */
  secs: number | null;
  /** Its artists as the track list credits them. */
  artist: string;
}

/** Someone a song credits, and what they did in MusicBrainz's words ("composer", "guitar"); nothing when it says only that they did it. */
export interface Role {
  id: string;
  name: string;
  what?: string[];
}

/** A song here as the edition's track list has it. */
export interface Listed {
  /** Its id in the library. */
  track: string;
  /** Its artists as the track list credits them, by their ids at MusicBrainz. */
  artists: { id: string; name: string }[];
  credits: { written?: Role[]; produced?: Role[]; performers?: Role[] };
}

/** The credits of a song, by heading, the headings it has none for left out: each person once, with what they did. */
export function creditLines(listed: Listed | undefined): [string, string[]][] {
  const w = strings.album.credits;
  const line = (r: Role) => {
    const what = (r.what ?? []).map((x) => w.roles[x] ?? x);
    return what.length ? `${r.name} (${what.join(', ')})` : r.name;
  };
  const c = listed?.credits ?? {};
  return (
    [
      [w.written, c.written ?? []],
      [w.produced, c.produced ?? []],
      [w.performers, c.performers ?? []],
    ] as [string, Role[]][]
  )
    .filter(([, roles]) => roles.length > 0)
    .map(([heading, roles]) => [heading, roles.map(line)]);
}

/** One of MusicBrainz's answers to "Find it…". */
export interface AlbumCandidate {
  id: string;
  title: string;
  artist: string;
  primary: string | null;
  secondary: string[];
  year: number | null;
}

/** One edition of an album: where and when it came out, on which label, and how many songs each of its discs holds. */
export interface Edition {
  id: string;
  title: string;
  date: string | null;
  country: string | null;
  status: string | null;
  labels: { name: string; catalog: string | null }[];
  format: string | null;
  discs: number[];
}

/** An album that wants a person's look. */
export interface AlbumLook {
  key: string;
  /** The album as it is here: its id (for its cover), its title and its artist. */
  albumId: string;
  name: string;
  artist: string;
  /** What it was taken for; nothing when nothing was found. */
  found: string | null;
  foundArtist: string | null;
  year: number | null;
  reasons: string[];
}

/** One of two albums that are probably one. */
export interface AlikeSide {
  key: string;
  /** Its id here, for its cover. */
  albumId: string;
  title: string;
  artist: string;
  year: number | null;
  songs: number;
}
/** Two albums the app did not make one by itself: joined, `to` takes the songs of `from`. `shared`: songs both have. */
export interface AlikeAlbums {
  from: AlikeSide;
  to: AlikeSide;
  shared: number;
}

/** One of two albums that are held side by side. */
export interface ComparedSide {
  title: string;
  artist: string;
  year: number | null;
  /** 0 when it is not known. */
  songs: number;
}
export interface ComparedSong {
  number: number | null;
  title: string;
  secs: number | null;
}
/** An album here beside the one it was taken for: a song of both, or of one of them, and what does not agree. */
export interface Compared {
  mine: ComparedSide;
  found: ComparedSide;
  rows: { disc: number; mine: ComparedSong | null; theirs: ComparedSong | null; differs: ('number' | 'title' | 'duration')[] }[];
  reasons: string[];
}

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

/**
 * What is known of an album, by its key; read again when the library changes (`stamp`). `null` while it is read,
 * in a browser, and for the songs without an album.
 */
export function useAlbumInfo(key: string | undefined, stamp: unknown): AlbumInfo | null {
  const [info, setInfo] = useState<AlbumInfo | null>(null);
  useEffect(() => {
    if (!key || !isDesktop()) return;
    let alive = true;
    void invoke<AlbumInfo | null>('music_album', { key }).then((i) => alive && setInfo(i), () => {});
    return () => {
      alive = false;
    };
  }, [key, stamp]);
  return info;
}

/** MusicBrainz's albums of that name, by that artist when one is given. */
export const searchAlbums = (title: string, artist: string) => invoke<AlbumCandidate[]>('music_search', { title, artist });
/** The person's own answer: this album is that one of MusicBrainz's, or has no match (`null`). */
export const setAlbumMatch = (key: string, group: string | null) => invoke<void>('music_set_match', { key, external: group }).then(() => refreshOnline());
export const albumEditions = (key: string) => invoke<Edition[]>('music_editions', { key });
/** The person picked an edition, or gave the choice back (`null`: the one their files fit best). */
export const setAlbumEdition = (key: string, release: string | null) => invoke<void>('music_set_edition', { key, release });
export const albumLookList = () => invoke<AlbumLook[]>('music_look_list');
/** It is right as it is, or has no match and needs none. */
export const albumLookOk = (key: string) => invoke<void>('music_look_ok', { key }).then(() => refreshOnline());

export const albumsAlike = () => invoke<AlikeAlbums[] | null>('music_album_alike').then((pairs) => pairs ?? []);
/** One album from now on, until it is taken back (`partAlbums`). */
export const joinAlbums = (a: string, b: string) => invoke<void>('music_album_join', { a, b }).then(() => refreshOnline());
export const partAlbums = (a: string, b: string) => invoke<void>('music_album_part', { a, b }).then(() => refreshOnline());
export const albumsAreTwo = (a: string, b: string) => invoke<void>('music_album_two', { a, b }).then(() => refreshOnline());

/** Nothing for an album that was taken for none. */
export const compareAlbum = (key: string) => invoke<Compared | null>('music_compare', { key });
/** The cover of the album it was taken for (`usePoster`): asked for online only while covers may be. */
export const foundCover = (key: string) => invoke<string | null>('music_found_cover', { key });

/**
 * What "Find it…" searches for first: what the library calls the album. A name that reads "Artist - Album" with no
 * artist beside it is taken apart, as the lookup itself does.
 */
export function searchOf(title: string, artist: string): { title: string; artist: string } {
  const at = artist ? -1 : title.indexOf(' - ');
  const [by, name] = at > 0 ? [title.slice(0, at).trim(), title.slice(at + 3).trim()] : ['', ''];
  return by && name ? { title: name, artist: by } : { title, artist };
}

/** Said in place of a failure's own words while "Look up my music" is off. */
export const lookupFailure = (e: unknown) => (String(e).includes('music-off') ? strings.album.match.off : strings.match.failed(String(e)));

/** What else an album is, the most telling first. */
const SECOND = ['Soundtrack', 'Live', 'Compilation', 'Remix', 'DJ-mix', 'Mixtape/Street', 'Demo', 'Spokenword', 'Interview', 'Audiobook', 'Audio drama'];

/**
 * An album's kind: the one the design system draws (it knows four), and the word for it ("Live album",
 * "Soundtrack"…). Nothing while MusicBrainz said nothing of it.
 */
export function kindOf(info: Pick<AlbumInfo, 'primary' | 'secondary'> | null): { kind: Album['kind']; word: string } | null {
  if (!info || (!info.primary && info.secondary.length === 0)) return null;
  const words = strings.album.kinds;
  const first = info.primary && words[info.primary] ? info.primary : null;
  // "Live album" is said of an album only: a live EP is an EP.
  const second = SECOND.find((s) => info.secondary.includes(s) && (s !== 'Live' || !first || first === 'Album'));
  const kind: Album['kind'] = second === 'Compilation' ? 'Compilation' : first === 'EP' ? 'EP' : first === 'Single' ? 'Single' : 'Album';
  return { kind, word: words[second ?? first ?? 'Album'] };
}

/**
 * When an album first came out, as far as it is known: a whole day (`date`, for the design system's own line), or a
 * month or a year in words.
 */
export function firstOf(first: string | null): { date?: string; words?: string; year: number } | null {
  const m = /^(\d{4})(?:-(\d{2}))?(?:-(\d{2}))?$/.exec(first ?? '');
  if (!m) return null;
  const year = Number(m[1]);
  // Noon, so the day is the same wherever the page is read.
  if (m[2] && m[3]) return { date: `${first}T12:00:00`, year };
  if (m[2]) return { words: new Date(year, Number(m[2]) - 1, 1).toLocaleDateString(undefined, { year: 'numeric', month: 'long' }), year };
  return { words: m[1], year };
}

/** An edition in a line: when, where, on which label, on what, and how many songs. */
export function editionLine(e: Edition): string {
  const when = firstOf(e.date);
  const day = when?.date ? new Date(when.date).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' }) : when?.words;
  const label = e.labels[0] ? [e.labels[0].name, e.labels[0].catalog].filter(Boolean).join(' ') : '';
  const songs = e.discs.reduce((sum, n) => sum + n, 0);
  return [day, e.country, label, e.format, songs > 0 ? strings.album.editions.songs(songs) : ''].filter(Boolean).join(' · ') || e.title;
}

/** Why a match is not sure, in words. */
export const reasonsOf = (reasons: string[]) => reasons.map((r) => strings.album.reasons[r]).filter(Boolean);
