/**
 * Music as its page lists it: songs, albums and artists built from the library, sorted and searched in memory
 * (fine up to a few tens of thousands of songs; the database's own search comes with the materialised tables).
 * No React here: plain functions, tested on their own.
 */
import type { Play } from './history';
import type { LibAlbum, LibTrack, Library } from './library';
import { byName, fold, matcher, nearest, nearness } from './listing';

export { fold };

export type MusicView = 'songs' | 'albums' | 'artists';
export type MusicSort = 'played' | 'added' | 'az' | 'za';
export const MUSIC_VIEWS: MusicView[] = ['songs', 'albums', 'artists'];
export const MUSIC_SORTS: MusicSort[] = ['played', 'added', 'az', 'za'];

/** The id of the one entry that holds every song without an album. */
export const NO_ALBUM = 'no-album';

export interface AlbumEntry {
  id: string;
  /** Empty for the songs without an album. */
  title: string;
  /** Empty when unknown, and for a compilation. */
  artist: string;
  /** Its songs are by several artists and it has none of its own: "Various artists". */
  various: boolean;
  year: number | null;
  tracks: LibTrack[];
  /** The library album whose cover it shows; empty for the songs without an album. */
  coverId: string;
  /** What it is looked up by (`musicLookup.ts`); nothing for the songs without an album, and outside the desktop app. */
  lookup?: string;
  /** Its discs' own names, by their number. */
  discNames?: Record<number, string>;
  /** What tells it from another of the same artist whose name begins the same, for the two to be told apart in a grid. */
  apart?: string;
  /** What it is called by itself, when the person gave it another name. */
  said?: { title: string; artist: string };
  /** When its newest song joined the library. */
  addedAt: number;
  /** How many songs the album has, when that is known. */
  total: number | null;
  /**
   * Too little of it is here for the Albums view (Settings → Library, "Albums shown"): it stays out of Albums and
   * of its artist's albums, its songs are among the artist's other songs, and a search still finds it.
   */
  partial: boolean;
}

/** How much of an album must be here for it to show in Albums, in percent (`settings.ts`): 0 shows every album. */
export type AlbumShare = 0 | 25 | 50 | 75 | 100;
export const ALBUM_SHARES: readonly AlbumShare[] = [0, 25, 50, 75, 100];

/** Whether too little of an album is here. An album whose size is not known is never too little. */
export function tooLittle(have: number, total: number | null | undefined, share: number): boolean {
  return share > 0 && !!total && have < total && have * 100 < total * share;
}

export interface ArtistEntry {
  id: string;
  /** Empty when unknown. */
  name: string;
  /** Their albums that show (`AlbumEntry.partial` ones are left out). */
  albums: AlbumEntry[];
  /** Their songs that have no album, and those of the albums that are left out. */
  loose: LibTrack[];
  songs: number;
  addedAt: number;
  /** Only named together with others ("Blood Axis & In Gowan Ring"): no song is by this name alone. */
  shared: boolean;
  /** Their other names, at MusicBrainz: a search finds them by any of these. */
  others?: string[];
}

export interface MusicIndex {
  songs: LibTrack[];
  albums: AlbumEntry[];
  artists: ArtistEntry[];
  /** The album a song is in (the no-album entry for a song without one). */
  albumOf: Map<string, AlbumEntry>;
  /** A song's other copies in the library, which are not listed (`LibTrack.copyOf`), by the id of the one that shows. */
  copiesOf: Map<string, LibTrack[]>;
}

const BETWEEN = /\s*[/;]\s*|,\s+|\s+(?:&|\+|and|with|feat\.?|ft\.?|featuring|vs\.?|x)\s+/i;

/**
 * Who a name stands for: itself, and each artist of a collaboration. A name is never split for its "&" alone, as a
 * band's own name may hold one ("Simon & Garfunkel"). A part counts as an artist when the library also has it by
 * itself, or, with a name of two words or more, together with someone else.
 */
function collaborations(names: string[], alone: ReadonlySet<string>): (name: string) => string[] {
  const partsOf = new Map<string, string[]>();
  const partners = new Map<string, Set<string>>();
  for (const name of names) {
    const parts = name.split(BETWEEN).map((p) => p.trim()).filter(Boolean);
    if (parts.length < 2 || partsOf.has(fold(name))) continue;
    partsOf.set(fold(name), parts);
    const keys = parts.map(fold);
    for (const key of keys) {
      const others = keys.filter((k) => k !== key).sort().join('\n');
      partners.set(key, (partners.get(key) ?? new Set()).add(others));
    }
  }
  const known = (part: string) => alone.has(fold(part)) || (/\s/.test(part) && (partners.get(fold(part))?.size ?? 0) > 1);
  return (name) => [...new Map([name, ...(partsOf.get(fold(name)) ?? []).filter(known)].map((n) => [fold(n), n])).values()];
}

/** From how many letters on two names that begin the same read the same in a grid, where the rest is cut off. */
const SAME_START = 20;
const wordsOf = (title: string) => title.trim().split(/\s+/).filter(Boolean);
/** How a word is compared: by its letters, or as it is when it has none ("+", "10''"). */
const plainWord = (word: string) => fold(word) || word;

/** How much two names have in common at their start: whole words, and letters. */
function commonStart(a: string[], b: string[]): { words: number; letters: number } {
  let words = 0;
  while (words < a.length && words < b.length && plainWord(a[words]) === plainWord(b[words])) words += 1;
  let letters = a.slice(0, words).join(' ').length + (words > 0 && words < a.length ? 1 : 0);
  const [x, y] = [plainWord(a[words] ?? ''), plainWord(b[words] ?? '')];
  for (let i = 0; i < x.length && x[i] === y[i]; i += 1) letters += 1;
  return { words, letters };
}

/**
 * Two albums of one artist whose names begin with the same twenty letters or more: each is given what tells it apart
 * ("10'' + Flexi"), and those of exactly one name their years. No other album is touched.
 */
function tellApart(albums: AlbumEntry[]): void {
  const theirs = new Map<string, { entry: AlbumEntry; words: string[] }[]>();
  for (const entry of albums) {
    const by = entry.various ? '' : fold(entry.artist);
    theirs.set(by, [...(theirs.get(by) ?? []), { entry, words: wordsOf(entry.title) }]);
  }
  for (const list of theirs.values()) {
    if (list.length < 2) continue;
    // By their words, so what has the most in common with a name is beside it
    const key = (words: string[]) => words.map(plainWord).join(' ');
    list.sort((a, b) => (key(a.words) < key(b.words) ? -1 : key(a.words) > key(b.words) ? 1 : 0));
    list.forEach(({ entry, words }, i) => {
      const beside = [list[i - 1], list[i + 1]].filter(Boolean).map((other) => ({ other, common: commonStart(words, other.words) }));
      const close = beside.filter((b) => b.common.letters >= SAME_START);
      if (close.length === 0) return;
      let from = Math.max(...close.map((b) => b.common.words));
      // "1" says little alone: "Vol. 1"
      if (from > 0 && from === words.length - 1 && /^\W*(?:\d{1,3}|[ivx]+)\W*$/i.test(words[from])) from -= 1;
      // "10 ''": the inches stay with their number
      if (from > 0 && /^['"′″’”]+\W*$/.test(words[from] ?? '') && /\d$/.test(words[from - 1])) from -= 1;
      const rest = words.slice(from).join(' ').replace(/[()[\]{}]/g, ' ').replace(/\s+/g, ' ').replace(/^[\s\-–—:,;·]+|[\s\-–—:,;·]+$/g, '');
      if (rest) entry.apart = rest;
      else if (entry.year && close.some((b) => b.other.entry.year !== entry.year)) entry.apart = String(entry.year);
    });
  }
}

const newest = (tracks: LibTrack[]) => tracks.reduce((m, t) => Math.max(m, t.addedAt ?? 0), 0);

/**
 * The library's music as songs, albums (songs without one share a single entry) and artists. A song that is in the
 * library more than once is listed once. `share`: how much of an album must be here for it to show in Albums.
 */
export function buildMusic(library: Pick<Library, 'tracks' | 'albums'>, share: number = 0): MusicIndex {
  const byId = new Map(library.tracks.map((t) => [t.id, t]));
  const copiesOf = new Map<string, LibTrack[]>();
  for (const t of library.tracks) if (t.copyOf) copiesOf.set(t.copyOf, [...(copiesOf.get(t.copyOf) ?? []), t]);
  const albums: AlbumEntry[] = [];
  const loose: LibTrack[] = [];
  const albumOf = new Map<string, AlbumEntry>();
  for (const a of library.albums) {
    const tracks = a.trackIds.map((id) => byId.get(id)).filter((t): t is LibTrack => !!t);
    if (!a.title.trim()) {
      loose.push(...tracks);
      continue;
    }
    const various = !a.artist && new Set(tracks.map((t) => fold(t.artist))).size > 1;
    const total = a.total ?? null;
    const entry: AlbumEntry = { id: a.id, title: a.title, artist: a.artist, various, year: a.year, tracks, coverId: a.id, lookup: a.key, discNames: a.discNames, said: a.said, addedAt: newest(tracks), total, partial: tooLittle(tracks.length, total, share) };
    albums.push(entry);
    for (const t of tracks) albumOf.set(t.id, entry);
  }
  tellApart(albums.filter((a) => !a.partial));
  if (loose.length > 0) {
    const entry: AlbumEntry = { id: NO_ALBUM, title: '', artist: '', various: true, year: null, tracks: loose, coverId: '', addedAt: newest(loose), total: null, partial: false };
    albums.push(entry);
    for (const t of loose) albumOf.set(t.id, entry);
  }

  // An artist is who an album is by; a song without an album belongs to its own artist. What several made together
  // is listed under their joint name and under each of them.
  const named = [...albums.flatMap((al) => (al.various ? al.tracks.map((t) => t.artist) : [al.artist])), ...loose.map((t) => t.artist)];
  const alone = new Set(named.map(fold));
  const whose = collaborations(named, alone);
  const artists = new Map<string, ArtistEntry>();
  const artist = (name: string) => {
    const key = fold(name);
    let a = artists.get(key);
    if (!a) {
      a = { id: artistId(name), name: name.trim(), albums: [], loose: [], songs: 0, addedAt: 0, shared: !alone.has(key) };
      artists.set(key, a);
    }
    return a;
  };
  for (const al of albums) {
    if (al.id === NO_ALBUM) continue;
    // A compilation is listed under each artist who has a song on it
    const names = (al.various ? al.tracks.map((t) => t.artist) : [al.artist]).flatMap(whose);
    for (const name of new Map(names.map((n) => [fold(n), n])).values()) {
      const a = artist(name);
      const theirs = al.various ? al.tracks.filter((t) => whose(t.artist).some((n) => fold(n) === fold(name))) : al.tracks;
      // An album that is mostly missing is not among their albums: its songs are among their other songs
      if (al.partial) a.loose.push(...theirs);
      else a.albums.push(al);
      a.songs += theirs.length;
      a.addedAt = Math.max(a.addedAt, al.addedAt);
    }
  }
  for (const t of loose) {
    for (const a of whose(t.artist).map(artist)) {
      a.loose.push(t);
      a.songs += 1;
      a.addedAt = Math.max(a.addedAt, t.addedAt ?? 0);
    }
  }
  return { songs: library.tracks.filter((t) => !t.copyOf), albums, artists: [...artists.values()], albumOf, copiesOf };
}

/** The same library with its artists' other names (`artistLookup.ts`), by the name each has here. */
export function withOtherNames(index: MusicIndex, names: Record<string, string[]>): MusicIndex {
  const by = new Map(Object.entries(names).map(([name, others]) => [fold(name), others]));
  if (by.size === 0) return index;
  return { ...index, artists: index.artists.map((a) => (by.has(fold(a.name)) ? { ...a, others: by.get(fold(a.name)) } : a)) };
}

/** Which of an artist's other names a search finds them by; nothing when their own name does. */
const otherName = (a: ArtistEntry, match: (text: string) => boolean) => (match(a.name) ? undefined : a.others?.find(match));

type History = ReadonlyMap<string, Play>;
const lastPlayed = (tracks: LibTrack[], history: History) => tracks.reduce((m, t) => Math.max(m, history.get(t.path)?.lastPlayedAt ?? 0), 0);

/** Sorts a list: by when it was last played or added (the latest first, the never-played after them by name), or by name. */
function sorted<T>(items: T[], sort: MusicSort, name: (x: T) => string, played: (x: T) => number, added: (x: T) => number): T[] {
  const az = byName(name);
  const by = (value: (x: T) => number) => (a: T, b: T) => value(b) - value(a) || az(a, b);
  const out = [...items];
  if (sort === 'played') out.sort(by(played));
  else if (sort === 'added') out.sort(by(added));
  else out.sort(sort === 'az' ? az : (a, b) => az(b, a));
  return out;
}

export function sortSongs(songs: LibTrack[], sort: MusicSort, history: History): LibTrack[] {
  return sorted(songs, sort, (t) => t.title, (t) => history.get(t.path)?.lastPlayedAt ?? 0, (t) => t.addedAt ?? 0);
}
export function sortAlbums(albums: AlbumEntry[], sort: MusicSort, history: History): AlbumEntry[] {
  return sorted(albums, sort, (a) => a.title, (a) => lastPlayed(a.tracks, history), (a) => a.addedAt);
}
export function sortArtists(artists: ArtistEntry[], sort: MusicSort, history: History): ArtistEntry[] {
  const tracks = (a: ArtistEntry) => [...a.albums.flatMap((al) => al.tracks), ...a.loose];
  return sorted(artists, sort, (a) => a.name, (a) => lastPlayed(tracks(a), history), (a) => a.addedAt);
}

export interface MusicResults {
  songs: LibTrack[];
  albums: AlbumEntry[];
  artists: ArtistEntry[];
  /** Nothing is spelled as it was typed: these come closest, the closest first. */
  close: boolean;
}

const songText = (t: LibTrack) => `${t.title} ${t.artist} ${t.album}`;
const albumText = (a: AlbumEntry) => `${a.title} ${a.artist} ${a.various ? a.tracks.map((t) => t.artist).join(' ') : ''}`;

/**
 * What a search finds: songs by title, artist or album; albums by title or artist; artists by name. An empty search
 * finds everything. An artist is found by their other names too. When nothing at all is spelled so, what comes closest (`close`).
 */
export function searchMusic(index: MusicIndex, query: string): MusicResults {
  const match = matcher(query);
  // Without a search, the albums that are mostly missing stay out; a search finds them
  if (!match) return { songs: index.songs, albums: index.albums.filter((a) => !a.partial), artists: index.artists, close: false };
  const [albums, artists] = [index.albums.filter((a) => a.id !== NO_ALBUM), index.artists.filter((a) => a.name !== '')];
  const found: MusicResults = {
    songs: index.songs.filter((t) => match(songText(t))),
    albums: albums.filter((a) => match(albumText(a))),
    artists: artists.filter((a) => match(a.name) || a.others?.some(match)),
    close: false,
  };
  const score = found.songs.length + found.albums.length + found.artists.length === 0 ? nearness(query) : null;
  if (!score) return found;
  return {
    songs: nearest(index.songs, score, songText, (t) => t.title),
    albums: nearest(albums, score, albumText, (a) => a.title),
    artists: nearest(artists, score, (a) => a.name, (a) => a.name),
    close: true,
  };
}

export interface MusicSuggestion {
  kind: 'song' | 'album' | 'artist';
  id: string;
  label: string;
  detail: string;
  /** An artist's other name, when that is what was typed. */
  other?: string;
}

/** A few of each kind for the search's list, names that start with what was typed first; or the closest first. */
export function suggestMusic(index: MusicIndex, query: string, each = 4): MusicSuggestion[] {
  const q = fold(query);
  if (!q) return [];
  const found = searchMusic(index, query);
  const match = matcher(query);
  const other = (a: ArtistEntry) => (match && !found.close ? otherName(a, match) : undefined);
  const first = <T>(items: T[], name: (x: T) => string) => {
    if (found.close) return items.slice(0, each);
    const starts = (x: T) => (fold(name(x)).startsWith(q) ? 0 : 1);
    return [...items].sort((a, b) => starts(a) - starts(b) || byName(name)(a, b)).slice(0, each);
  };
  return [
    ...first(found.artists, (a) => other(a) ?? a.name).map((a): MusicSuggestion => ({ kind: 'artist', id: a.id, label: a.name, detail: '', other: other(a) })),
    ...first(found.albums, (a) => a.title).map((a): MusicSuggestion => ({ kind: 'album', id: a.id, label: a.title, detail: a.artist })),
    ...first(found.songs, (t) => t.title).map((t): MusicSuggestion => ({ kind: 'song', id: t.id, label: t.title, detail: [t.artist, t.album].filter(Boolean).join(' · ') })),
  ];
}

/** An artist's id, by their name. */
export const artistId = (name: string) => `artist:${fold(name)}`;

/**
 * The album a page is open on. When the library was read again and it is gone (it was made one with another in Edit
 * details), the album its first song is in now.
 */
export const albumStillOpen = (index: MusicIndex, open: { id: string; song?: string }) =>
  index.albums.find((a) => a.id === open.id) ?? (open.song ? index.albumOf.get(open.song) : undefined);

/** The library album behind an entry, for the pieces that still take one (the album page, the cover). */
export function asLibAlbum(entry: AlbumEntry): LibAlbum {
  return { id: entry.coverId || entry.id, title: entry.title, artist: entry.artist, year: entry.year, trackIds: entry.tracks.map((t) => t.id), discNames: entry.discNames };
}
