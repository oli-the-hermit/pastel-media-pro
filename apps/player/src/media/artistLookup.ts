/**
 * Artists looked up at MusicBrainz (the desktop app's `artist_work.rs`): what an artist's page shows beyond their
 * songs, "Find this artist online", their other names for the search, and "Same artist?". As with albums
 * (`musicLookup.ts`), nothing here asks the internet: the desktop app does, while "Look up my music" is on.
 */
import { useEffect, useState } from 'react';
import { isDesktop } from '@pastel-studio/desktop';
import { strings } from '../strings';
import type { AlbumEntry } from './music';
import { refreshOnline } from './online';

/** Someone as MusicBrainz has them. */
export interface Person {
  id: string;
  name: string;
  /** What tells them from others of that name: "Canadian singer-songwriter". */
  about: string | null;
  /** "Person", "Group", "Orchestra", "Choir", "Character" or "Other". */
  kind: string | null;
  /** Two letters; `area` is the place in words. */
  country: string | null;
  area: string | null;
  /** Born or founded, and died or parted: "1943-11-07", "1943-11" or "1943". */
  begin: string | null;
  end: string | null;
  ended: boolean;
}

/** MusicBrainz's kind of an album, as it names it. */
export interface AlbumKind {
  primary: string | null;
  secondary: string[];
}

export interface ArtistInfo {
  /** As an album's (`AlbumInfo.state`). */
  state: string | null;
  /** Who they were taken for wants a person's look, and why. */
  look: boolean;
  reasons: string[];
  person: Person | null;
  /** The files' own genres; MusicBrainz's only when the files name none. */
  genres: string[];
  genresOnline: boolean;
  /** Several artists named together: nobody to look for. */
  joint: boolean;
  /** The kinds of their albums that were matched, by the album's id. */
  kinds: Record<string, AlbumKind>;
  /** Artists are looked up, and this one may be. */
  on: boolean;
}

/** An artist as the library has them. */
export interface ArtistSide {
  name: string;
  albums: number;
  songs: number;
}
export interface UnsureArtist {
  here: ArtistSide;
  person: Person;
  reasons: string[];
}
/** Two names that are probably one artist: `to` is the one to keep. */
export interface AlikeArtists {
  from: ArtistSide;
  to: ArtistSide;
}
export interface ArtistLooks {
  unsure: UnsureArtist[];
  alike: AlikeArtists[];
}

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

/** What is known of an artist, by their name; read again when the library changes (`stamp`). `null` while it is read and in a browser. */
export function useArtistInfo(name: string, stamp: unknown): ArtistInfo | null {
  const [info, setInfo] = useState<ArtistInfo | null>(null);
  useEffect(() => {
    if (!name || !isDesktop()) return;
    let alive = true;
    void invoke<ArtistInfo | null>('music_artist', { name }).then((i) => alive && setInfo(i), () => {});
    return () => {
      alive = false;
    };
  }, [name, stamp]);
  return info;
}

const NO_NAMES: Record<string, string[]> = {};

/** The other names of the library's artists, by the name the library has: what the search reads too. */
export function useArtistNames(stamp: unknown): Record<string, string[]> {
  const [names, setNames] = useState(NO_NAMES);
  useEffect(() => {
    if (!isDesktop()) return;
    let alive = true;
    void invoke<Record<string, string[]> | null>('music_artist_names').then((n) => alive && setNames(n ?? NO_NAMES), () => {});
    return () => {
      alive = false;
    };
  }, [stamp]);
  return names;
}

export const searchArtists = (name: string) => invoke<Person[]>('music_artist_search', { name });
/** The person's own answer: this artist is that one of MusicBrainz's, or has no match (`null`). */
export const setArtistMatch = (name: string, id: string | null) => invoke<void>('music_artist_set_match', { name, external: id }).then(() => refreshOnline());
export const artistLookOk = (name: string) => invoke<void>('music_artist_look_ok', { name }).then(() => refreshOnline());
export const artistLooks = () => invoke<ArtistLooks>('music_artist_look_list');
/** One name for both from now on; what comes back takes it back again (`partArtists`). */
export const joinArtists = (from: string, to: string) => invoke<unknown>('music_artist_join', { from, to });
export const partArtists = (joined: unknown) => invoke<void>('music_artist_part', { joined });
export const artistsAreTwo = (a: string, b: string) => invoke<void>('music_artist_two', { a, b }).then(() => refreshOnline());
/** Opens the artist's page at MusicBrainz in the browser. */
export const openArtistPage = (name: string) => invoke<void>('music_artist_open', { name });

const yearOf = (date: string | null) => /^\d{4}/.exec(date ?? '')?.[0] ?? '';

/** Where an artist is from, in words. MusicBrainz has codes of its own ("XE") that are no country: the area then. */
function placeOf(p: Person): string {
  let country = '';
  try {
    country = p.country ? (new Intl.DisplayNames('en', { type: 'region', fallback: 'none' }).of(p.country) ?? '') : '';
  } catch {
    // Not a region's code
  }
  return country || p.area || '';
}

/** "1943–2007", "Born 1943"; a group's "Since 1994", "1994–2005". Nothing when no year is known. */
function yearsOf(p: Person): string {
  const w = strings.artist.years;
  const [begin, end] = [yearOf(p.begin), yearOf(p.end)];
  const one = p.kind === 'Person' || p.kind === 'Character';
  if (begin && end) return begin === end ? begin : `${begin}–${end}`;
  if (begin) return one ? w.born(begin) : p.ended ? w.formed(begin) : w.since(begin);
  return end ? (one ? w.died(end) : w.until(end)) : '';
}

/** Someone in a few facts: what they are, where they are from, and when. */
export const personFacts = (p: Person): string[] => [strings.artist.kinds[p.kind ?? ''] ?? '', placeOf(p), yearsOf(p)].filter(Boolean);

/** Someone in a line: what tells them from others of that name first. */
export const personLine = (p: Person) => [p.about ?? '', ...personFacts(p)].filter(Boolean).join(' · ') || undefined;

/** An artist's facts for their page: none of a match that is not sure. */
export const artistDetails = (info: ArtistInfo | null): string[] => (info ? [...(info.person && !info.look ? personFacts(info.person) : []), info.genres.slice(0, 3).join(', ')].filter(Boolean) : []);

export type AlbumGroup = 'albums' | 'eps' | 'singles' | 'live' | 'compilations';
const GROUPS: AlbumGroup[] = ['albums', 'eps', 'singles', 'live', 'compilations'];

/** Under which heading an album stands on its artist's page. One whose kind is not known is an album. */
function groupOf(album: AlbumEntry, kind: AlbumKind | undefined): AlbumGroup {
  const also = kind?.secondary ?? [];
  if (album.various || also.includes('Compilation')) return 'compilations';
  // A live EP is an EP
  if (kind?.primary === 'EP') return 'eps';
  if (kind?.primary === 'Single') return 'singles';
  return also.includes('Live') ? 'live' : 'albums';
}

/** An artist's albums under their headings, in each as they came. */
export function albumGroups(albums: AlbumEntry[], kinds: Record<string, AlbumKind>): [AlbumGroup, AlbumEntry[]][] {
  return GROUPS.map((g): [AlbumGroup, AlbumEntry[]] => [g, albums.filter((a) => groupOf(a, kinds[a.id]) === g)]).filter(([, list]) => list.length > 0);
}

/** Why it is not sure who an artist is, in words. */
export const artistReasons = (reasons: string[]) => reasons.map((r) => strings.artist.reasons[r]).filter(Boolean);
