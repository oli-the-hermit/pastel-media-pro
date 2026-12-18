import { describe, expect, it } from 'vitest';
import type { Play } from './history';
import type { LibSeries, LibVersion, LibVideo } from './library';
import {
  buildCategory, buildHome, buildShelf, clipKindsIn, hasRows, inVerticalGroup, isUpright, isVertical, sagasOf, episodesOf, genresOf, nextEpisode, searchEpisodes, searchStreaming, seriesState, shelve, sortSeries, sortVideos, suggestStreaming, verticalGroups, videoState, withPeople,
} from './streaming';

let n = 0;
const video = (title: string, more: Partial<LibVideo> = {}): LibVideo => ({
  id: `v${n++}`,
  title,
  year: null,
  season: null,
  episode: null,
  episodeTitle: null,
  fileName: `${title}.mkv`,
  path: `D:/Videos/${title}-${n}.mkv`,
  ...more,
});
const ep = (season: number, episode: number, addedAt = 0) => video('Dark', { season, episode, addedAt, duration: 3000 });

const heat = video('Heat', { year: 1995, duration: 10200, addedAt: 30, genres: ['Crime', 'Thriller'], categories: ['crime', 'thriller'], rating: 8.3 });
const ronin = video('Ronin', { year: 1998, duration: 7300, addedAt: 20, genres: ['Crime'], categories: ['crime'], rating: 7.2 });
const quiet = video('The Quiet Earth', { year: 1985, duration: 5400, addedAt: 10 });
const unknown = video('Home video'); // no length: it stays a film
const jamboo = video('Coco Jamboo', { year: 1996, duration: 215, addedAt: 40 });
const special = ep(0, 1);
const [e1, e2, e3] = [ep(1, 1, 5), ep(1, 2, 5), ep(2, 1, 50)];
const dark: LibSeries = { id: 's0', title: 'Dark', episodes: [special, e1, e2, e3] };
const lost: LibSeries = { id: 's1', title: 'Lost', episodes: [video('Lost', { season: 1, episode: 1, addedAt: 15 })] };

const shelves = shelve({ movies: [heat, ronin, quiet, unknown, jamboo], series: [dark, lost] });

const play = (v: LibVideo, position: number, at: number, finished = false): [string, Play] => [
  v.path,
  { path: v.path, position, duration: v.duration ?? 0, finished, count: 1, lastPlayedAt: at },
];
const none = new Map<string, Play>();

it('finds titles by their people too, after those found by name, each once', () => {
  const found = withPeople(searchStreaming(shelves, 'heat'), shelves, [{ films: [ronin.id, heat.id], series: [] }]);
  expect(found.films).toEqual([heat, ronin]);
  expect(withPeople(shelves, shelves, [])).toBe(shelves);
});

it('finds a series by the name of one of its episodes', () => {
  const named: LibSeries = { id: 's9', title: 'Dark', episodes: [video('Dark', { season: 1, episode: 1, episodeTitle: 'Secrets' })] };
  expect(searchStreaming(shelve({ movies: [], series: [named] }), 'secrets').series).toEqual([named]);
});

describe('a film with several files', () => {
  const file = (id: string, missing = false): LibVersion => ({ id, path: `D:/F/${id}.mkv`, fileName: `${id}.mkv`, duration: 6000, width: 1, height: 1, size: 1, missing, edition: null });
  const film = video('Heat', { path: 'D:/F/best.mkv', duration: 6000, versions: [file('best'), file('other'), file('gone', true)] });
  const at = (id: string, when: number) => new Map([play({ ...film, path: `D:/F/${id}.mkv` }, 600, when)]);

  it('is the best one until another is watched, and then goes on with that one', () => {
    expect(shelve({ movies: [film], series: [] }).films[0].path).toBe('D:/F/best.mkv');
    const other = shelve({ movies: [film], series: [] }, at('other', 9)).films[0];
    expect([other.id, other.path, other.fileName]).toEqual([film.id, 'D:/F/other.mkv', 'other.mkv']);
    expect(videoState(other, at('other', 9))).toBe('progress');
  });

  it('never goes on with a file that cannot be found', () => {
    expect(shelve({ movies: [film], series: [] }, at('gone', 9)).films[0].path).toBe('D:/F/best.mkv');
  });
});

describe('an episode with several files', () => {
  const file = (id: string): LibVersion => ({ id, path: `D:/S/${id}.mkv`, fileName: `${id}.mkv`, duration: 3000, width: 1, height: 1, size: 1, missing: false, edition: null });
  const first = video('Twin', { season: 1, episode: 1, path: 'D:/S/big.mkv', duration: 3000, versions: [file('big'), file('small')] });
  const second = video('Twin', { season: 1, episode: 2, duration: 3000 });
  const twin: LibSeries = { id: 's7', title: 'Twin', episodes: [first, second] };
  const small = { ...first, path: 'D:/S/small.mkv' };

  it('is one episode: the best copy until another is watched, and then that one', () => {
    // Nothing to change: the series is the very one the library has
    expect(shelve({ movies: [], series: [twin, dark] }).series).toEqual([twin, dark]);
    expect(shelve({ movies: [], series: [twin] }).series[0]).toBe(twin);
    const watched = new Map([play(small, 600, 9)]);
    const now = shelve({ movies: [], series: [twin] }, watched).series[0];
    expect(now.episodes.map((e) => [e.id, e.path])).toEqual([[first.id, 'D:/S/small.mkv'], [second.id, second.path]]);
    expect(now.episodes[1]).toBe(second);
  });

  it('has the watch state of the copy watched last, and the series goes on by it', () => {
    // The small copy was seen to its end after the large one was left part-way: the episode is watched
    const history = new Map([play(first, 600, 5), play(small, 3000, 9, true)]);
    const now = shelve({ movies: [], series: [twin] }, history).series[0];
    expect(videoState(now.episodes[0], history)).toBe('watched');
    expect(videoState(first, history)).toBe('progress');
    expect(seriesState(now, history)).toBe('progress');
    expect(nextEpisode(now, history)).toBe(second);
  });
});

describe('the shelves', () => {
  it('puts a video where the person said, whatever its length', () => {
    const short = video('Short', { duration: 300, shelf: 'film' });
    const long = video('Concert', { duration: 9000, shelf: 'clip' });
    const found = shelve({ movies: [short, long], series: [] });
    expect([found.films, found.clips]).toEqual([[short], [long]]);
  });

  it('puts the upright clips in a section of their own, and not with Clips', () => {
    const up = { width: 1080, height: 1920 };
    const phone = video('Phone', { ...up, duration: 40, shelf: 'clip' });
    const long = video('Long and upright', { ...up, duration: 9000, shelf: 'clip' });
    const said = video('A film, the person says', { ...up, duration: 9000, shelf: 'film' });
    const wide = video('Wide', { width: 1920, height: 1080, duration: 40, shelf: 'clip' });
    // The web version's library says no shelf: an upright video is a clip there too, however long
    const web = video('Web', { ...up, duration: 9000 });
    const found = shelve({ movies: [phone, long, said, wide, web], series: [] });
    expect([found.verticals, found.clips, found.films]).toEqual([[phone, long, web], [wide], [said]]);
    expect([isVertical(phone), isVertical(said), isVertical(wide), isUpright({ width: 1080, height: 1080 }), isUpright({})]).toEqual([true, false, false, false, false]);
    // Found by a search, and suggested, as their own kind
    expect(searchStreaming(found, 'upright').verticals).toEqual([long]);
    expect(suggestStreaming(found, 'phone').map((s) => [s.kind, s.label])).toEqual([['vertical', 'Phone']]);
  });

  it('groups the upright videos: the liked, the new, the unseen and their kinds, each only while it says something', () => {
    const now = 1_800_000_000;
    const day = 86400;
    const a = video('A', { addedAt: now - 2 * day, clipKind: 'short' });
    const b = video('B', { addedAt: now - 20 * day, clipKind: 'web' });
    const c = video('C', { addedAt: now - 40 * day });
    const seen = new Map<string, Play>([[c.path, { path: c.path, position: 10, duration: 10, finished: true, count: 1, lastPlayedAt: now }]]);
    const none = () => false;
    expect(verticalGroups([a, b, c], seen, none, now)).toEqual(['all', 'new', 'unseen', 'web', 'short']);
    expect(verticalGroups([a, b, c], seen, (v) => v === b, now)).toEqual(['all', 'liked', 'new', 'unseen', 'web', 'short']);
    // All of them new, none of them seen: neither group says more than All
    expect(verticalGroups([a], new Map(), none, now)).toEqual(['all', 'short']);
    expect(verticalGroups([], new Map(), none, now)).toEqual(['all']);
    expect(inVerticalGroup([a, b, c], 'new', seen, none, now)).toEqual([a]);
    expect(inVerticalGroup([a, b, c], 'unseen', seen, none, now)).toEqual([a, b]);
    expect(inVerticalGroup([a, b, c], 'liked', seen, (v) => v === b, now)).toEqual([b]);
    expect(inVerticalGroup([a, b, c], 'web', seen, none, now)).toEqual([b]);
    expect(inVerticalGroup([a, b, c], 'all', seen, none, now)).toEqual([a, b, c]);
    // One taken out of the feed is in no group but Hidden, which comes last; the other groups count without it
    const off = (v: LibVideo) => v === a;
    expect(verticalGroups([a, b, c], seen, none, now, off)).toEqual(['all', 'unseen', 'web', 'hidden']);
    expect(inVerticalGroup([a, b, c], 'all', seen, none, now, off)).toEqual([b, c]);
    expect(inVerticalGroup([a, b, c], 'short', seen, none, now, off)).toEqual([]);
    expect(inVerticalGroup([a, b, c], 'hidden', seen, none, now, off)).toEqual([a]);
  });

  it('puts short videos with Clips and the rest, also the ones of unknown length, with Movies', () => {
    expect(shelves.clips).toEqual([jamboo]);
    expect(shelves.films).toEqual([heat, ronin, quiet, unknown]);
    expect(shelves.series).toHaveLength(2);
  });
});

describe('what was watched', () => {
  it('counts a video as in progress only once enough was seen to pick it up', () => {
    expect(videoState(heat, none)).toBe('unwatched');
    expect(videoState(heat, new Map([play(heat, 10, 1)]))).toBe('unwatched');
    expect(videoState(heat, new Map([play(heat, 900, 1)]))).toBe('progress');
    expect(videoState(heat, new Map([play(heat, 10000, 1, true)]))).toBe('watched');
  });

  it('counts a series as watched when every episode is, in progress once one was started', () => {
    expect(seriesState(dark, none)).toBe('unwatched');
    expect(seriesState(dark, new Map([play(e1, 3000, 1, true)]))).toBe('progress');
    expect(seriesState(dark, new Map([special, e1, e2, e3].map((e, i) => play(e, 3000, i, true))))).toBe('watched');
  });

});

describe('the episode a series goes on with', () => {
  it('watches the seasons before the specials', () => {
    expect(episodesOf(dark)).toEqual([e1, e2, e3, special]);
  });
  it('starts a series never played at its first episode', () => {
    expect(nextEpisode(dark, none)).toBe(e1);
  });
  it('stays on the episode left part-way', () => {
    expect(nextEpisode(dark, new Map([play(e1, 3000, 1, true), play(e2, 600, 2)]))).toBe(e2);
  });
  it('moves on to the one after the episode watched last', () => {
    expect(nextEpisode(dark, new Map([play(e1, 3000, 1, true), play(e2, 3000, 2, true)]))).toBe(e3);
  });
  it('comes back for an episode that was skipped, once the end is reached', () => {
    expect(nextEpisode(dark, new Map([play(e1, 3000, 1, true), play(e3, 3000, 2, true), play(special, 3000, 3, true)]))).toBe(e2);
  });
  it('starts again once everything was watched', () => {
    expect(nextEpisode(dark, new Map([special, e1, e2, e3].map((e, i) => play(e, 3000, i, true))))).toBe(e1);
  });
});

describe('the order', () => {
  const titles = (videos: LibVideo[]) => videos.map((v) => v.title);
  it('sorts films by when they were added, watched, by name and by year', () => {
    const history = new Map([play(quiet, 900, 9), play(ronin, 900, 5)]);
    expect(titles(sortVideos(shelves.films, 'added', history))).toEqual(['Heat', 'Ronin', 'The Quiet Earth', 'Home video']);
    expect(titles(sortVideos(shelves.films, 'watched', history))).toEqual(['The Quiet Earth', 'Ronin', 'Heat', 'Home video']);
    expect(titles(sortVideos(shelves.films, 'az', history))).toEqual(['Heat', 'Home video', 'The Quiet Earth', 'Ronin']);
    expect(titles(sortVideos(shelves.films, 'za', history))).toEqual(['Ronin', 'The Quiet Earth', 'Home video', 'Heat']);
    expect(titles(sortVideos(shelves.films, 'year', history))).toEqual(['Ronin', 'Heat', 'The Quiet Earth', 'Home video']);
  });
  it('sorts series by their newest episode', () => {
    expect(sortSeries(shelves.series, 'added', none).map((s) => s.title)).toEqual(['Dark', 'Lost']);
    expect(sortSeries(shelves.series, 'za', none).map((s) => s.title)).toEqual(['Lost', 'Dark']);
  });
});

describe('the search', () => {
  it('finds films by title, year and genre, and series by title', () => {
    expect(searchStreaming(shelves, 'qui ear').films).toEqual([quiet]);
    expect(searchStreaming(shelves, '1995').films).toEqual([heat]);
    expect(searchStreaming(shelves, 'crime').films).toEqual([heat, ronin]);
    expect(searchStreaming(shelves, 'dar').series).toEqual([dark]);
    expect(searchStreaming(shelves, '').films).toHaveLength(4);
  });
  it('suggests a few of each kind', () => {
    expect(suggestStreaming(shelves, 'co').map((s) => [s.kind, s.label])).toEqual([['clip', 'Coco Jamboo']]);
    expect(suggestStreaming(shelves, 'h').map((s) => [s.kind, s.label, s.detail])).toEqual([
      ['film', 'Heat', '1995'],
      ['film', 'Home video', ''],
    ]);
    expect(suggestStreaming(shelves, '  ')).toEqual([]);
  });

  it('finds a title by its name where it was made, and by what it was called before the person named it', () => {
    const spirited = video('Spirited Away', { year: 2001, duration: 7500, originalTitle: 'Sen to Chihiro no Kamikakushi' });
    const mine = video('Friday film', { duration: 7000, said: { title: 'Le Samouraï', year: 1967 } });
    const heist: LibSeries = { id: 's5', title: 'Money Heist', originalTitle: 'La casa de papel', episodes: [ep(1, 1)] };
    const all = { films: [spirited, mine, heat], clips: [], verticals: [], series: [heist, dark] };
    expect(searchStreaming(all, 'chihiro').films).toEqual([spirited]);
    expect(searchStreaming(all, 'samourai').films).toEqual([mine]);
    expect(searchStreaming(all, 'casa papel').series).toEqual([heist]);
    expect(suggestStreaming(all, 'sen to').map((s) => s.label)).toEqual(['Spirited Away']);
  });

  it('finds a title by the person’s own words for it, when they are given', () => {
    const also = { video: (v: LibVideo) => (v === heat ? 'noir Rainy day' : ''), series: (s: LibSeries) => (s === dark ? 'To rewatch' : '') };
    expect(searchStreaming(shelves, 'noir', also).films).toEqual([heat]);
    expect(searchStreaming(shelves, 'rainy', also).films).toEqual([heat]);
    expect(searchStreaming(shelves, 'rewatch', also).series).toEqual([dark]);
    expect(searchStreaming(shelves, 'noir').films).toEqual([]);
  });

  it('finds episodes by their own name, the ones that start with what was typed first', () => {
    const named = (season: number, episode: number, episodeTitle: string) => video('Dark', { season, episode, episodeTitle, still: `still-${season}-${episode}` });
    const [secrets, lies, double, special] = [named(1, 1, 'Secrets'), named(1, 2, 'Lies and Secrets'), named(2, 1, 'Double Lives'), named(0, 1, 'Secret origins')];
    const show: LibSeries = { id: 's7', key: 'dark', title: 'Dark', poster: 'dark-poster', episodes: [special, secrets, lies, double] };
    const other: LibSeries = { id: 's8', key: 'lost', title: 'Lost', episodes: [video('Lost', { season: 1, episode: 4, episodeTitle: 'Walkabout secret' })] };
    const all = { films: [heat], clips: [], verticals: [], series: [show, other] };

    // In the order they are watched (a special after the seasons), those that start with it first
    expect(searchEpisodes(all, 'secret').map((f) => [f.series.title, f.episode.episodeTitle])).toEqual([
      ['Dark', 'Secrets'],
      ['Dark', 'Secret origins'],
      ['Dark', 'Lies and Secrets'],
      ['Lost', 'Walkabout secret'],
    ]);
    expect(searchEpisodes(all, 'secret', 2)).toHaveLength(2);
    expect(searchEpisodes(all, 'dark')).toEqual([]); // the series' name is not an episode's
    expect(searchEpisodes(all, ' ')).toEqual([]);

    // Among the suggestions: after the series, with its series and number, opened by its file
    expect(suggestStreaming(all, 'double').map((s) => [s.kind, s.label, s.detail, s.series, s.id, s.picture])).toEqual([
      ['series', 'Dark', '', undefined, 's7', 'dark-poster'],
      ['episode', 'Double Lives', 'Dark · S2 E1', 'dark', double.path, 'still-2-1'],
    ]);
  });
});

describe('Home', () => {
  it('suggests what waits when nothing was watched, the newest first in its rows', () => {
    const home = buildHome(shelves, none);
    expect(home.continuing).toEqual([]);
    expect(home.newFilms.map((v) => v.title)).toEqual(['Heat', 'Ronin', 'The Quiet Earth']);
    expect(home.newSeries.map((s) => s.title)).toEqual(['Dark', 'Lost']);
    expect(home.hero).toHaveLength(6);
    expect(home.hero.slice(0, 2).map((p) => [p.reason, p.series?.title ?? p.video.title])).toEqual([
      ['new', 'Dark'],
      ['new', 'Heat'],
    ]);
    expect(new Set(home.hero.map((p) => p.id)).size).toBe(6);
  });

  it('puts what was left part-way first: a film where it was, a series at its next episode', () => {
    const history = new Map([play(heat, 900, 5), play(e1, 3000, 9, true), play(jamboo, 60, 7)]);
    const home = buildHome(shelves, history);
    expect(home.continuing.map((p) => [p.series?.title ?? p.video.title, p.video.id])).toEqual([
      ['Dark', e2.id],
      ['Coco Jamboo', jamboo.id],
      ['Heat', heat.id],
    ]);
    // The banner leaves clips to their row
    expect(home.hero.slice(0, 2).map((p) => [p.reason, p.series?.title ?? p.video.title])).toEqual([
      ['continue', 'Dark'],
      ['continue', 'Heat'],
    ]);
  });

  it('makes a row for a category several films are of, and one for several series', () => {
    expect(buildHome(shelves, none).genres).toEqual([{ category: 'crime', films: [heat, ronin] }]);
    expect(buildHome(shelves, none).seriesGenres).toEqual([]);
    const [a, b, c] = [{ ...dark, categories: ['drama', 'mystery'] }, { ...lost, categories: ['mystery', 'drama'] }, { ...lost, id: 's2', title: 'Alone', categories: ['western'] }];
    // The larger first, then by name; one series alone makes no row
    expect(buildHome({ ...shelves, series: [a, b, c] }, none).seriesGenres).toEqual([
      { category: 'drama', series: [a, b] },
      { category: 'mystery', series: [a, b] },
    ]);
  });

  it('lists the best by score, the best first, where there are two or more', () => {
    expect(buildHome(shelves, none).topFilms).toEqual([heat, ronin]);
    // A film under the mark is not among them, and one film alone makes no row
    const low = { ...quiet, rating: 6.9 };
    expect(buildHome({ ...shelves, films: [low, ronin] }, none).topFilms).toEqual([]);
    expect(buildHome(shelves, none).topSeries).toEqual([]);
    const [a, b] = [{ ...dark, rating: 8.7 }, { ...lost, rating: 9.1 }];
    expect(buildHome({ ...shelves, series: [a, b] }, none).topSeries).toEqual([b, a]);
  });
});

describe('a shelf’s own rows', () => {
  const category = (name: string, n: number) => Array.from({ length: n }, (_, i) => video(`${name} ${i}`, { duration: 6000, categories: [name] }));

  it('are of that shelf alone, with one for every category several titles are of', () => {
    const films = ['action', 'comedy', 'drama', 'horror', 'war', 'western'].flatMap((c, i) => category(c, i + 1));
    const all = { ...shelves, films };
    // Home keeps to the four largest; Movies has them all, but the one with a single film
    expect(buildHome(all, none).genres.map((g) => g.category)).toEqual(['western', 'war', 'horror', 'drama']);
    const movies = buildShelf(all, 'movies', none);
    expect(movies.genres.map((g) => g.category)).toEqual(['western', 'war', 'horror', 'drama', 'comedy']);
    expect([movies.newSeries, movies.topSeries, movies.seriesGenres]).toEqual([[], [], []]);

    const history = new Map([play(heat, 900, 5), play(e1, 3000, 9, true), play(jamboo, 60, 7)]);
    expect(buildShelf(shelves, 'movies', history).continuing.map((p) => p.id)).toEqual([heat.id]);
    expect(buildShelf(shelves, 'series', history).continuing.map((p) => p.id)).toEqual([dark.id]);
  });

  it('are none where nothing is known of the titles', () => {
    const alone = video('Alone', { duration: 6000 });
    expect(hasRows(buildShelf({ ...shelves, films: [alone] }, 'movies', none))).toBe(false);
    // Continue watching alone would hide the others
    const started = buildShelf({ ...shelves, films: [alone, video('Another', { duration: 6000 })] }, 'movies', new Map([play(alone, 900, 5)]));
    expect(started.continuing).toHaveLength(1);
    expect(hasRows(started)).toBe(false);
    expect(hasRows(buildShelf(shelves, 'movies', none))).toBe(true);
  });

  it('on a category’s page are of its titles; the banner takes the best after the new ones, and a saga is whole', () => {
    const saga = { id: 7, name: 'The saga' };
    const films = [
      ...Array.from({ length: 5 }, (_, i) => video(`Old ${i}`, { year: 1980 + i, duration: 6000, addedAt: 1 + i, categories: ['crime'], rating: i === 1 ? 9 : 5 })),
      video('In the saga', { year: 1990, duration: 6000, categories: ['crime'], saga }),
      video('Its other film', { year: 1991, duration: 6000, categories: ['comedy'], saga }),
    ];
    const page = buildCategory({ ...shelves, films }, 'movies', 'crime', none);
    expect(page.genres).toEqual([]);
    expect(page.sagas.map((s) => s.films.length)).toEqual([2]);
    expect(page.hero.slice(0, 2).map((p) => [p.reason, p.video.title])).toEqual([['new', 'Old 4'], ['new', 'Old 3']]);
    expect(page.hero.some((p) => p.video.title === 'Its other film')).toBe(false);
    // Two films over the mark make it a list of the best
    const rated = films.map((f) => (f.title === 'Old 0' ? { ...f, rating: 8 } : f));
    expect(buildCategory({ ...shelves, films: rated }, 'movies', 'crime', none).hero.slice(2, 4).map((p) => [p.reason, p.video.title])).toEqual([['top', 'Old 1'], ['top', 'Old 0']]);
  });
});

it('shows a title’s genres as they were found, or the categories the person chose for it, by name', () => {
  expect(genresOf(heat)).toEqual(['Crime', 'Thriller']);
  expect(genresOf({ genres: ['Crimen'], categories: ['crime'] })).toEqual(['Crimen']);
  // Chosen in Edit details: the found words are left out, the categories say it
  expect(genresOf({ genres: [], categories: ['science-fiction', 'anime', 'made-up'] })).toEqual(['Sci-fi', 'Anime', 'made-up']);
  expect(genresOf({})).toEqual([]);
});

it('gathers the films of a saga in the order they came out, where two or more are here', () => {
  const saga = { id: 7, name: 'The saga' };
  const films = [
    video('The return', { year: 1983, saga: saga }),
    video('A new start', { year: 1977, saga: saga }),
    video('Undated', { saga: saga }),
    video('Alone', { year: 2001, saga: { id: 9, name: 'A lonely saga' } }),
    video('Alien', { year: 1979, saga: { id: 3, name: 'Alien' } }),
    video('Aliens', { year: 1986, saga: { id: 3, name: 'Alien' } }),
    video('Heat', { year: 1995 }),
  ];
  const found = sagasOf(films);
  expect(found.map((c) => [c.name, c.films.map((f) => f.title)])).toEqual([
    ['Alien', ['Alien', 'Aliens']],
    ['The saga', ['A new start', 'The return', 'Undated']],
  ]);
  // Home has a row of them
  expect(buildHome({ films, clips: [], verticals: [], series: [] }, new Map()).sagas.map((c) => c.id)).toEqual([3, 7]);
  expect(sagasOf([])).toEqual([]);
});

describe('clips', () => {
  // As the desktop app sends them: on their shelf by its one rule, with a kind when it is sure of one
  const talk = video('Talk', { year: 2024, duration: 2700, shelf: 'clip', clipKind: 'web', channel: 'Slow Talks' });
  const song = video('Song', { duration: 240, shelf: 'clip', clipKind: 'music', channel: 'SomeBandVEVO', artist: 'Some Band' });
  const phone = video('VID_0001', { duration: 40, shelf: 'clip', clipKind: 'short' });
  const holiday = video('Holiday', { duration: 300, shelf: 'clip' });
  const short = video('Meshes', { year: 1943, duration: 840, shelf: 'film' });
  const found = shelve({ movies: [heat, talk, song, phone, holiday, short], series: [] });

  it('are what the desktop app put on that shelf: a long download is one, a short film TMDB knows is not', () => {
    expect([found.films, found.clips]).toEqual([[heat, short], [talk, song, phone, holiday]]);
  });

  it('have the kinds some clip is of, in the order of their tabs', () => {
    expect(clipKindsIn(found.clips)).toEqual(['music', 'web', 'short']);
    expect(clipKindsIn([holiday])).toEqual([]);
  });

  it('are found by who put them online, and a music video by its artist; a suggestion says who', () => {
    expect(searchStreaming(found, 'slow talks').clips).toEqual([talk]);
    expect(searchStreaming(found, 'some band').clips).toEqual([song]);
    expect(searchStreaming(found, 'somebandv').clips).toEqual([song]);
    expect(suggestStreaming(found, 'talk').map((s) => [s.kind, s.label, s.detail])).toEqual([['clip', 'Talk', 'Slow Talks']]);
    expect(suggestStreaming(found, 'song').map((s) => s.detail)).toEqual(['Some Band']);
    expect(suggestStreaming(found, 'holi').map((s) => s.detail)).toEqual(['']);
    // A film is still told apart by its year
    expect(suggestStreaming(found, 'mesh').map((s) => [s.kind, s.detail])).toEqual([['film', '1943']]);
  });
});
