/**
 * Streaming as its page lists it: the library's videos on three shelves (films, series, clips), what was watched
 * of each, filtered, sorted and searched in memory, and what Home suggests. No React here: plain functions, tested
 * on their own.
 */
import { progressOf, resumePoint, type Play } from './history';
import type { ClipKind, LibSeries, LibVersion, LibVideo, Library } from './library';
import { strings } from '../strings';
import { byName, firstFew, fold, latestFirst, matcher } from './listing';
import { filesOf, partsOf, playFor } from './parts';

/** Streaming's sections: Home, the three shelves, then the person's own collections and watchlists (ux.md §6, 2026-12-09). */
export type StreamingSection = 'home' | 'movies' | 'series' | 'clips' | 'verticals' | 'collections' | 'watchlists';
export const STREAMING_SECTIONS: StreamingSection[] = ['home', 'movies', 'series', 'clips', 'verticals', 'collections', 'watchlists'];

export type WatchState = 'unwatched' | 'progress' | 'watched';

export type VideoSort = 'added' | 'watched' | 'az' | 'za' | 'year' | 'rating' | 'length';
/** Films and clips; a series has no year of its own, so it has no Year order, and no length. */
export const VIDEO_SORTS: VideoSort[] = ['added', 'watched', 'az', 'za', 'year', 'rating', 'length'];
export const SERIES_SORTS: VideoSort[] = ['added', 'watched', 'az', 'za', 'rating'];

/** A video that is not an episode and is shorter than this (seconds) is a clip, not a film (open question O19). */
export const CLIP_MAX = 20 * 60;
/** How many titles a row of Home holds. */
export const ROW_MAX = 20;
/** How many titles Home's banner suggests (the design system's HeroBanner shows no more). */
export const HERO_MAX = 6;
/** A title is among the best of the library from this score (of 10) on. */
export const TOP_SCORE = 7;
/** How many rows of categories Home has for films, and for series. */
const CATEGORY_ROWS = 4;

type History = ReadonlyMap<string, Play>;

export interface Shelves {
  films: LibVideo[];
  clips: LibVideo[];
  /** The upright clips (Plan 11): they have a section of their own, and are not among `clips`. */
  verticals: LibVideo[];
  series: LibSeries[];
}

/** The kinds of clips, in the order their tabs come. */
export const CLIP_KINDS: ClipKind[] = ['music', 'web', 'home', 'short'];
/** The kinds these clips have, in that order. */
export const clipKindsIn = (clips: LibVideo[]): ClipKind[] => CLIP_KINDS.filter((k) => clips.some((c) => c.clipKind === k));

/** Taller than wide, as a phone films. */
export const isUpright = (v: { width?: number | null; height?: number | null }) => !!v.width && !!v.height && v.height > v.width;
/**
 * The shelf the desktop app put it on (one rule, in clips.rs: what the person said, a film TMDB knows, a downloaded
 * video, else its length). Without that (the web version's library), a video whose length is known and short; one
 * whose length is not known stays a film.
 */
export const isClip = (v: LibVideo) => (v.shelf ? v.shelf === 'clip' : isUpright(v) || (v.duration != null && v.duration > 0 && v.duration < CLIP_MAX));
/** An upright clip, whatever its length: it is in the upright videos' section, and only there. */
export const isVertical = (v: LibVideo) => isClip(v) && isUpright(v);

/** A film, or an episode, as one of its versions: the same title, with that file's path, length and picture. */
export function asVersion(v: LibVideo, of: LibVersion): LibVideo {
  return { ...v, path: of.path, fileName: of.fileName, duration: of.duration, width: of.width, height: of.height, size: of.size, hdr: of.hdr, channels: of.channels, audio: of.audio, subtitles: of.subtitles, missing: of.missing, parts: of.parts };
}

/** A film, or an episode, with several versions is the one watched last, so it goes on there; before that, the best of them. */
function lastWatchedVersion(v: LibVideo, history: History): LibVideo {
  if (!v.versions || v.versions.length < 2) return v;
  const at = (x: LibVersion) => (x.missing ? 0 : Math.max(...(partsOf(x) ?? [x]).map((p) => history.get(p.path)?.lastPlayedAt ?? 0)));
  const last = v.versions.reduce((a, b) => (at(b) > at(a) ? b : a));
  return at(last) > 0 ? asVersion(v, last) : v;
}

/** A series with each episode as the copy of it watched last, as a film is; the series itself when that changes nothing. */
function standing(series: LibSeries, history: History): LibSeries {
  let changed = false;
  const episodes = series.episodes.map((e) => {
    const now = lastWatchedVersion(e, history);
    if (now !== e) changed = true;
    return now;
  });
  return changed ? { ...series, episodes } : series;
}

const NO_HISTORY: History = new Map();

/** The library's videos on their shelves. */
export function shelve(library: Pick<Library, 'movies' | 'series'>, history: History = NO_HISTORY): Shelves {
  const movies = library.movies.map((v) => lastWatchedVersion(v, history));
  const clips = movies.filter(isClip);
  return { films: movies.filter((v) => !isClip(v)), clips: clips.filter((v) => !isUpright(v)), verticals: clips.filter(isUpright), series: library.series.map((s) => standing(s, history)) };
}

export const videoName = (v: LibVideo) => v.title || v.fileName;

/**
 * The groups of the upright videos, where a shelf has its categories: all of them, the liked, the new, the unseen,
 * each kind of clip, and those taken out of the feed.
 */
export type VerticalGroup = 'all' | 'liked' | 'new' | 'unseen' | 'hidden' | ClipKind;
/** How long an upright video is new: since it joined the library. */
export const NEW_DAYS = 14;

/**
 * The upright videos of a group. `liked` says whether one is; `now` is in seconds since 1970. One taken out of the
 * feed (`off`) is in no group but its own, Hidden, from where it can be shown again.
 */
export function inVerticalGroup(
  videos: LibVideo[],
  group: VerticalGroup,
  history: History,
  liked: (v: LibVideo) => boolean,
  now = Date.now() / 1000,
  off: (v: LibVideo) => boolean = () => false,
): LibVideo[] {
  if (group === 'hidden') return videos.filter(off);
  const shown = videos.filter((v) => !off(v));
  if (group === 'all') return shown;
  if (group === 'liked') return shown.filter(liked);
  if (group === 'new') return shown.filter((v) => (v.addedAt ?? 0) > now - NEW_DAYS * 86400);
  if (group === 'unseen') return shown.filter((v) => videoState(v, history) === 'unwatched');
  return shown.filter((v) => v.clipKind === group);
}

/**
 * The groups these upright videos have, All first: Liked once one is; New and Not seen yet while they leave some
 * out (a group that is all of them says nothing); the kinds some of them are of; and Hidden, last, once one was
 * taken out of the feed.
 */
export function verticalGroups(
  videos: LibVideo[],
  history: History,
  liked: (v: LibVideo) => boolean,
  now = Date.now() / 1000,
  off: (v: LibVideo) => boolean = () => false,
): VerticalGroup[] {
  const shown = videos.filter((v) => !off(v));
  const count = (group: VerticalGroup) => inVerticalGroup(shown, group, history, liked, now).length;
  const some = (group: VerticalGroup) => count(group) > 0 && count(group) < shown.length;
  return [
    'all',
    ...(count('liked') > 0 ? (['liked'] as const) : []),
    ...(['new', 'unseen'] as const).filter(some),
    ...clipKindsIn(shown),
    ...(shown.length < videos.length ? (['hidden'] as const) : []),
  ];
}

/** A video is in progress once enough of it was seen to pick it up there (history.ts `resumePoint`). A film in parts is one video. */
export function videoState(v: LibVideo, history: History): WatchState {
  const play = playFor(v, history);
  if (!play) return 'unwatched';
  if (play.finished) return 'watched';
  return resumePoint(play) > 0 ? 'progress' : 'unwatched';
}

/** Seconds left of a video that was started; 0 when its length is not known. */
export function leftOf(v: LibVideo, history: History): number {
  const play = playFor(v, history);
  const length = play?.duration || v.duration || 0;
  return play && length > 0 ? Math.max(0, length - play.position) : 0;
}

/** A series' episodes in the order they are watched: its seasons, then its specials. */
export function episodesOf(series: LibSeries): LibVideo[] {
  return [...series.episodes.filter((e) => e.season !== 0), ...series.episodes.filter((e) => e.season === 0)];
}

/** Watched once every episode is; in progress once any was started. */
export function seriesState(series: LibSeries, history: History): WatchState {
  const states = series.episodes.map((e) => videoState(e, history));
  if (states.length > 0 && states.every((s) => s === 'watched')) return 'watched';
  return states.some((s) => s !== 'unwatched') ? 'progress' : 'unwatched';
}

/** How much of a series was seen, 0 to 1: its episodes' own progress, together. */
export function seriesProgress(series: LibSeries, history: History): number {
  if (series.episodes.length === 0) return 0;
  return series.episodes.reduce((sum, e) => sum + progressOf(playFor(e, history)), 0) / series.episodes.length;
}

/**
 * The episode a series goes on with: the one watched last when it was left part-way, otherwise the first one after
 * it that is not watched (or, past the end, the first one that is not). A series never started, or watched to its
 * end, starts at its first episode.
 */
export function nextEpisode(series: LibSeries, history: History): LibVideo | null {
  // An episode whose file can't be found is never the one to go on with.
  const episodes = episodesOf(series).filter((e) => !e.missing);
  if (episodes.length === 0) return null;
  const playedAt = (e: LibVideo) => playFor(e, history)?.lastPlayedAt ?? -1;
  let last = -1;
  episodes.forEach((e, i) => {
    if (playedAt(e) >= 0 && (last < 0 || playedAt(e) >= playedAt(episodes[last]))) last = i;
  });
  if (last < 0) return episodes[0];
  if (videoState(episodes[last], history) === 'progress') return episodes[last];
  const open = (e: LibVideo) => videoState(e, history) !== 'watched';
  return episodes.slice(last + 1).find(open) ?? episodes.find(open) ?? episodes[0];
}

/** A category of films or series, or everything. */
export type Category = 'all' | keyof typeof strings.streaming.categories;

/** The categories a shelf has titles in: Anime first, the others by name. */
export function categoriesIn(titles: { categories?: string[] }[]): Category[] {
  const there = new Set(titles.flatMap((t) => t.categories ?? []));
  const names = strings.streaming.categories;
  return (Object.keys(names) as (keyof typeof names)[])
    .filter((key) => there.has(key))
    .sort((a, b) => Number(b === 'anime') - Number(a === 'anime') || names[a].localeCompare(names[b]));
}

/** Only the titles of a category; everything for `all`. */
export function inCategory<T extends { categories?: string[] }>(titles: T[], category: Category): T[] {
  return category === 'all' ? titles : titles.filter((t) => t.categories?.includes(category));
}

/** A category's name, or its key when it has none here. */
export const categoryName = (key: string) => (strings.streaming.categories as Record<string, string>)[key] ?? key;

/**
 * A title's genres as they are shown: the words found for it, or, once the person chose its categories themselves
 * (Edit details; the found words are left out then), those by name.
 */
export const genresOf = (t: { genres?: string[]; categories?: string[] }): string[] => (t.genres?.length ? t.genres : (t.categories ?? []).map(categoryName));

const seriesName = (s: LibSeries) => s.title;
const newestOf = (s: LibSeries) => s.episodes.reduce((m, e) => Math.max(m, e.addedAt ?? 0), 0);
const lastWatched = (v: LibVideo, history: History) => playFor(v, history)?.lastPlayedAt ?? 0;
const seriesWatched = (s: LibSeries, history: History) => s.episodes.reduce((m, e) => Math.max(m, lastWatched(e, history)), 0);

/** Films or clips in an order: the latest added or watched first, by name, or the newest year first (no year last). */
export function sortVideos(videos: LibVideo[], sort: VideoSort, history: History): LibVideo[] {
  const az = byName(videoName);
  const out = [...videos];
  if (sort === 'added') out.sort(latestFirst((v) => v.addedAt ?? 0, videoName));
  else if (sort === 'watched') out.sort(latestFirst((v) => lastWatched(v, history), videoName));
  else if (sort === 'year') out.sort(latestFirst((v) => v.year ?? 0, videoName));
  // The best and the longest first; what has no score, or no known length, last.
  else if (sort === 'rating') out.sort(latestFirst((v) => v.rating ?? 0, videoName));
  else if (sort === 'length') out.sort(latestFirst((v) => v.duration ?? 0, videoName));
  else out.sort(sort === 'za' ? (a, b) => az(b, a) : az);
  return out;
}

/** Series in an order: by their newest episode, the one watched last, or by name. */
export function sortSeries(series: LibSeries[], sort: VideoSort, history: History): LibSeries[] {
  const az = byName(seriesName);
  const out = [...series];
  if (sort === 'added') out.sort(latestFirst(newestOf, seriesName));
  else if (sort === 'watched') out.sort(latestFirst((s) => seriesWatched(s, history), seriesName));
  else if (sort === 'rating') out.sort(latestFirst((s) => s.rating ?? 0, seriesName));
  else out.sort(sort === 'za' ? (a, b) => az(b, a) : az);
  return out;
}

/**
 * What a title is found by beside its name: its name where it was made ("Sen to Chihiro no Kamikakushi"), and what
 * it was called before the person gave it a name of their own.
 */
const otherNames = (t: { originalTitle?: string | null; said?: { title: string } | null }) => `${t.originalTitle ?? ''} ${t.said?.title ?? ''}`;

/** More words a title is found by, kept apart from the library: its labels and the collections it is in. */
export interface AlsoBy {
  video: (v: LibVideo) => string;
  series: (s: LibSeries) => string;
}

/**
 * What a search finds: films, clips and series by title, original title, year or genre (and by `also`, the person's
 * own words for them), and series by an episode's name. An empty search finds everything.
 */
export function searchStreaming(shelves: Shelves, query: string, also?: AlsoBy): Shelves {
  const match = matcher(query);
  if (!match) return shelves;
  // A downloaded video is found by its channel, a music video by its artist.
  const video = (v: LibVideo) => match(`${videoName(v)} ${otherNames(v)} ${v.year ?? ''} ${genresOf(v).join(' ')} ${v.channel ?? ''} ${v.artist ?? ''} ${also?.video(v) ?? ''}`);
  return {
    films: shelves.films.filter(video),
    clips: shelves.clips.filter(video),
    verticals: shelves.verticals.filter(video),
    series: shelves.series.filter(
      (s) => match(`${s.title} ${otherNames(s)} ${s.year ?? ''} ${genresOf(s).join(' ')} ${also?.series(s) ?? ''}`) || s.episodes.some((e) => !!e.episodeTitle && match(e.episodeTitle)),
    ),
  };
}

/** An episode a search found by its name, with its series. */
export interface FoundEpisode {
  series: LibSeries;
  episode: LibVideo;
}

/** How many episodes a search lists. */
export const EPISODES_MAX = 24;

/** The episodes whose own name has what was typed: names that start with it first, then by series, in the order they are watched. */
export function searchEpisodes(shelves: Shelves, query: string, most = EPISODES_MAX): FoundEpisode[] {
  const match = matcher(query);
  if (!match) return [];
  const typed = fold(query);
  return shelves.series
    .flatMap((series) => episodesOf(series).filter((e) => !!e.episodeTitle && match(e.episodeTitle)).map((episode) => ({ series, episode })))
    .map((found, at) => ({ found, at, late: fold(found.episode.episodeTitle ?? '').startsWith(typed) ? 0 : 1 }))
    .sort((a, b) => a.late - b.late || a.at - b.at)
    .slice(0, most)
    .map((x) => x.found);
}

/** What a search found, and the titles of the people it found, after them. */
export function withPeople(found: Shelves, all: Shelves, people: { films: string[]; series: string[] }[]): Shelves {
  if (people.length === 0) return found;
  const films = new Set(people.flatMap((p) => p.films));
  const series = new Set(people.flatMap((p) => p.series));
  const theirs = (v: LibVideo) => films.has(v.id) || filesOf(v).some((x) => films.has(x.id));
  const also = <T>(mine: T[], more: T[]) => [...mine, ...more.filter((x) => !mine.includes(x))];
  return {
    films: also(found.films, all.films.filter(theirs)),
    clips: also(found.clips, all.clips.filter(theirs)),
    verticals: also(found.verticals, all.verticals.filter(theirs)),
    series: also(found.series, all.series.filter((s) => !!s.key && series.has(s.key))),
  };
}

export interface StreamingSuggestion {
  kind: 'film' | 'series' | 'episode' | 'clip' | 'vertical';
  /** The title's id; an episode's is its file's path. */
  id: string;
  label: string;
  /** Its year; an episode's series and number. */
  detail: string;
  /** An episode's series, by its key. */
  series?: string;
  /** The hash of its poster, or of another picture of it. */
  picture: string | null;
}

/** A few of each kind for the search's list, names that start with what was typed first. */
export function suggestStreaming(shelves: Shelves, query: string, each = 4): StreamingSuggestion[] {
  if (!matcher(query)) return [];
  const found = searchStreaming(shelves, query);
  // A film by its year; a downloaded clip by who made it.
  const video = (kind: 'film' | 'clip' | 'vertical') => (v: LibVideo): StreamingSuggestion => ({
    kind,
    id: v.id,
    label: videoName(v),
    detail: (kind !== 'film' ? (v.artist ?? v.channel) : undefined) ?? (v.year ? String(v.year) : ''),
    picture: v.poster ?? v.backdrop ?? v.still ?? null,
  });
  return [
    ...firstFew(found.films, query, videoName, each).map(video('film')),
    ...firstFew(found.series, query, seriesName, each).map((s): StreamingSuggestion => ({ kind: 'series', id: s.id, label: s.title, detail: s.year ? String(s.year) : '', picture: s.poster ?? s.backdrop ?? null })),
    ...searchEpisodes(shelves, query, each).map(({ series, episode }): StreamingSuggestion => ({
      kind: 'episode',
      id: episode.path,
      label: episode.episodeTitle ?? '',
      detail: [series.title, strings.videos.episodeShort(episode.season, episode.episode)].filter(Boolean).join(' · '),
      series: series.key ?? series.id,
      picture: episode.still ?? series.poster ?? series.backdrop ?? null,
    })),
    ...firstFew(found.clips, query, videoName, each).map(video('clip')),
    ...firstFew(found.verticals, query, videoName, each).map(video('vertical')),
  ];
}

/** A saga with the films of it that are in the library, in the order they came out. */
export interface Saga {
  id: number;
  name: string;
  films: LibVideo[];
}

/**
 * The sagas two or more films of the library are of, by name. One film alone is no saga here: its page
 * says what it is of.
 */
export function sagasOf(films: LibVideo[]): Saga[] {
  const byId = new Map<number, Saga>();
  for (const film of films) {
    if (!film.saga) continue;
    const { id, name } = film.saga;
    const of = byId.get(id) ?? { id, name, films: [] };
    of.films.push(film);
    byId.set(id, of);
  }
  const az = byName(videoName);
  return [...byId.values()]
    .filter((c) => c.films.length > 1)
    .map((c) => ({ ...c, films: [...c.films].sort((a, b) => (a.year ?? 9999) - (b.year ?? 9999) || az(a, b)) }))
    .sort(byName((c: Saga) => c.name));
}

/** One title Home suggests: a film or a clip, or a series with the episode it goes on with. */
export interface HomePick {
  /** The title's id: the film's, or the series'. */
  id: string;
  /** Why it is suggested. */
  reason: 'continue' | 'new' | 'top' | 'unwatched';
  /** What Play starts: the film, or the series' next episode. */
  video: LibVideo;
  series?: LibSeries;
}

export interface Home {
  /** The banner: a few titles in progress, then the newest, then ones not watched yet. */
  hero: HomePick[];
  /** Started and not finished, the latest first. A series shows the episode it goes on with. */
  continuing: HomePick[];
  newFilms: LibVideo[];
  newSeries: LibSeries[];
  /** The best of the library by score, the best first: none with fewer than two. */
  topFilms: LibVideo[];
  topSeries: LibSeries[];
  /** A row per category that several films are of, and per category that several series are of: the largest of each. */
  genres: { category: string; films: LibVideo[] }[];
  seriesGenres: { category: string; series: LibSeries[] }[];
  /** The sagas several films are of. */
  sagas: Saga[];
}

/** How a title taken off Continue watching is remembered: by its series' key, or by the film's id. */
export const hideKey = (p: HomePick) => (p.series ? `series:${p.series.key ?? p.series.id}` : `film:${p.video.id}`);

/** The titles taken off Continue watching, and when: each comes back once it is watched again. */
export function hiddenOf(saved: ReadonlyMap<string, { kind: string; key: string; addedAt: number }>): ReadonlyMap<string, number> {
  return new Map([...saved.values()].filter((s) => s.kind === 'hide').map((s) => [s.key, s.addedAt]));
}

/** Only what can be played: files that can't be found stay on their own shelves, marked. */
function playable(all: Shelves): Shelves {
  return {
    films: all.films.filter((v) => !v.missing),
    clips: all.clips.filter((v) => !v.missing),
    verticals: all.verticals.filter((v) => !v.missing),
    series: all.series.map((s) => ({ ...s, episodes: s.episodes.filter((e) => !e.missing) })).filter((s) => s.episodes.length > 0),
  };
}

/** What was started and not finished, the latest first: films and clips, and series with the episode they go on with. */
export function continueWatching(all: Shelves, history: History, hidden: ReadonlyMap<string, number> = new Map()): HomePick[] {
  const shelves = playable(all);
  const at = (p: HomePick) => (p.series ? seriesWatched(p.series, history) : lastWatched(p.video, history));
  const name = (p: HomePick) => (p.series ? p.series.title : videoName(p.video));
  const picks = [
    ...[...shelves.films, ...shelves.clips].filter((v) => videoState(v, history) === 'progress').map((v): HomePick => ({ id: v.id, reason: 'continue', video: v })),
    ...shelves.series
      .filter((s) => seriesState(s, history) === 'progress')
      .flatMap((s): HomePick[] => {
        const video = nextEpisode(s, history);
        return video ? [{ id: s.id, reason: 'continue', video, series: s }] : [];
      }),
  ];
  return picks.filter((p) => at(p) > (hidden.get(hideKey(p)) ?? -1)).sort(latestFirst(at, name));
}

/**
 * The titles a banner suggests: three in progress at most, two of the newest, then the best by score where a page
 * asks for them, then ones that wait; whatever is left fills it.
 */
function featuredOf({ continuing, fresh, best, waiting }: { continuing: HomePick[]; fresh: HomePick[]; best: HomePick[]; waiting: HomePick[] }): HomePick[] {
  const hero: HomePick[] = [];
  const take = (from: HomePick[], most: number) => {
    let left = most;
    for (const p of from) {
      if (left <= 0 || hero.length >= HERO_MAX) return;
      if (hero.some((h) => h.id === p.id)) continue;
      hero.push(p);
      left -= 1;
    }
  };
  const started = (p: HomePick) => continuing.some((c) => c.id === p.id);
  take(continuing.filter((p) => p.series || !isClip(p.video)), 3);
  take(fresh.filter((p) => !started(p)), 2);
  take(best.filter((p) => !started(p)), HERO_MAX);
  take(waiting, HERO_MAX);
  take(continuing, HERO_MAX);
  take(fresh, HERO_MAX);
  return hero;
}

/** Only one shelf of these, and only one category of it when that is said. */
export function shelfOf(all: Shelves, shelf: 'movies' | 'series', category: string = 'all'): Shelves {
  const only = category as Category;
  return shelf === 'movies' ? { films: inCategory(all.films, only), series: [], clips: [], verticals: [] } : { films: [], series: inCategory(all.series, only), clips: [], verticals: [] };
}

/** The rows Movies or Series opens on (Plan 10's Round Y): Home's, of that shelf alone, and one for every category with several titles. */
export function buildShelf(all: Shelves, shelf: 'movies' | 'series', history: History, hidden?: ReadonlyMap<string, number>): Home {
  return buildHome(shelfOf(all, shelf), history, hidden, { categoryRows: Infinity });
}

/**
 * What a category's own page shows over its grid (Plan 7's Round J): a banner that takes the best by score after what
 * is in progress and new, the same rows, and the sagas some film of the category is of, whole.
 */
export function buildCategory(all: Shelves, shelf: 'movies' | 'series', category: string, history: History, hidden?: ReadonlyMap<string, number>): Home {
  const of = shelfOf(all, shelf, category);
  const here = new Set(of.films);
  return {
    ...buildHome(of, history, hidden, { categoryRows: 0, best: true }),
    sagas: sagasOf(playable(all).films).filter((saga) => saga.films.some((f) => here.has(f))).slice(0, ROW_MAX),
  };
}

/**
 * Whether a shelf can open on its rows: one of them has to lead to the rest of it. A library without dates, scores
 * and categories has none, and a film left part-way would be a page of its own there, with the others out of sight.
 */
export const hasRows = (home: Home): boolean =>
  [home.newFilms, home.newSeries, home.topFilms, home.topSeries, home.genres, home.seriesGenres].some((row) => row.length > 0);

/**
 * What Home shows, from the shelves and what was watched; `buildShelf` and `buildCategory` ask it for less.
 * `categoryRows` is how many categories get a row, `best` whether the banner suggests the best by score.
 */
export function buildHome(all: Shelves, history: History, hidden: ReadonlyMap<string, number> = new Map(), { categoryRows = CATEGORY_ROWS, best: suggestBest = false } = {}): Home {
  const shelves = playable(all);
  const film = (reason: HomePick['reason']) => (v: LibVideo): HomePick => ({ id: v.id, reason, video: v });
  const show = (reason: HomePick['reason']) => (s: LibSeries): HomePick | null => {
    const video = nextEpisode(s, history);
    return video ? { id: s.id, reason, video, series: s } : null;
  };
  const picked = (p: HomePick | null): p is HomePick => p !== null;
  const name = (p: HomePick) => (p.series ? p.series.title : videoName(p.video));
  const added = (p: HomePick) => (p.series ? newestOf(p.series) : (p.video.addedAt ?? 0));

  const continuing = continueWatching(all, history, hidden);

  // Without a date there is no "new": a library that has none has no such rows.
  const dated = <T>(items: T[], date: (x: T) => number) => items.filter((x) => date(x) > 0);
  const newFilms = sortVideos(dated(shelves.films, (v) => v.addedAt ?? 0), 'added', history).slice(0, ROW_MAX);
  const newSeries = sortSeries(dated(shelves.series, newestOf), 'added', history).slice(0, ROW_MAX);

  const waiting = [
    ...shelves.films.filter((v) => videoState(v, history) === 'unwatched').map(film('unwatched')),
    ...shelves.series.filter((s) => seriesState(s, history) === 'unwatched').map(show('unwatched')).filter(picked),
  ].sort((a, b) => added(a) - added(b) || byName(name)(a, b));

  // The categories are the shelves' tabs, so a row's "See all" has somewhere to go.
  const largest = <T extends { categories?: string[] }>(titles: T[], nameOf: (t: T) => string) => {
    const by = new Map<string, T[]>();
    for (const t of titles) for (const c of t.categories ?? []) by.set(c, [...(by.get(c) ?? []), t]);
    return [...by]
      .filter(([, of]) => of.length >= 2)
      .sort((a, b) => b[1].length - a[1].length || categoryName(a[0]).localeCompare(categoryName(b[0])))
      .slice(0, categoryRows)
      .map(([category, of]) => ({ category, titles: [...of].sort(byName(nameOf)).slice(0, ROW_MAX) }));
  };
  const genres = largest(shelves.films, videoName).map(({ category, titles }) => ({ category, films: titles }));
  const seriesGenres = largest(shelves.series, seriesName).map(({ category, titles }) => ({ category, series: titles }));

  const best = <T extends { rating?: number | null }>(titles: T[]) => titles.filter((t) => (t.rating ?? 0) >= TOP_SCORE);
  const several = <T>(titles: T[]) => (titles.length >= 2 ? titles.slice(0, ROW_MAX) : []);
  const topFilms = several(sortVideos(best(shelves.films), 'rating', history));
  const topSeries = several(sortSeries(best(shelves.series), 'rating', history));

  const fresh = [...newFilms.map(film('new')), ...newSeries.map(show('new')).filter(picked)].sort(latestFirst(added, name));
  const rated = suggestBest ? [...topFilms.map(film('top')), ...topSeries.map(show('top')).filter(picked)] : [];
  const hero = featuredOf({ continuing, fresh, best: rated, waiting });

  return { hero, continuing: continuing.slice(0, ROW_MAX), newFilms, newSeries, topFilms, topSeries, genres, seriesGenres, sagas: sagasOf(shelves.films).slice(0, ROW_MAX) };
}
