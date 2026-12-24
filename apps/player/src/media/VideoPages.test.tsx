import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import { strings } from '../strings';
import { EMPTY_LIBRARY, type LibVersion, type LibVideo, type Library } from './library';
import { PlaybackProvider } from './playback';
import { StreamingPage } from './StreamingPage';
import { placesOfSeries, placesOfVideo } from './VideoPages';

let n = 0;
const video = (title: string, more: Partial<LibVideo> = {}): LibVideo => ({
  id: `v${n++}`,
  title,
  year: null,
  season: null,
  episode: null,
  episodeTitle: null,
  fileName: `${title}.mkv`,
  path: `D:\\Videos\\${title}.mkv`,
  ...more,
});

const ep = (season: number, episode: number, episodeTitle: string | null = null) =>
  video('Dark', { season, episode, episodeTitle, fileName: `Dark.S0${season}E0${episode}.mkv`, path: `D:\\Videos\\Dark\\Dark.S0${season}E0${episode}.mkv` });

/** A copy of the second episode of season 1, which is in two files. */
const copy = (id: string, name: string, height: number): LibVersion => ({ id, path: `D:\\Videos\\Dark\\${name}`, fileName: name, duration: 3000, width: Math.round((height * 16) / 9), height, size: height * 1e6, missing: false, edition: null });
const TWICE = [copy('v80', 'Dark.S01E02.2160p.mkv', 2160), copy('v81', 'Dark.S01E02.720p.mkv', 720)];

const LIBRARY: Library = {
  ...EMPTY_LIBRARY,
  roots: ['D:\\Videos'],
  movies: [
    video('Heat', { year: 1995, fileName: 'Heat (1995).mkv', rating: 7.9, ratingSource: 'TMDB' }),
    video('Ronin', {
      year: 1998,
      path: 'D:/Videos/big.mkv',
      versions: [
        { id: 'v90', path: 'D:/Videos/big.mkv', fileName: 'big.mkv', duration: 7300, width: 3840, height: 2160, size: 40e9, missing: false, edition: null },
        { id: 'v91', path: 'D:/Videos/small.mkv', fileName: 'small.mkv', duration: 7000, width: 1280, height: 720, size: 1e9, missing: false, edition: 'Unrated' },
      ],
    }),
  ],
  series: [{ id: 's0', title: 'Dark', episodes: [ep(0, 1, 'Behind the scenes'), ep(1, 1, 'Secrets'), { ...ep(1, 2), path: TWICE[0].path, fileName: TWICE[0].fileName, width: 3840, height: 2160, versions: TWICE }, ep(2, 1, 'Beginnings and Endings')] }],
};

function open(view: 'movies' | 'series') {
  const user = userEvent.setup();
  render(
    <PlaybackProvider>
      <StreamingPage library={LIBRARY} />
    </PlaybackProvider>,
  );
  return user.click(screen.getByRole('radio', { name: strings.streaming.views[view].label })).then(() => user);
}

describe('Where a title belongs', () => {
  const labels = (places: { label: string }[]) => places.map((p) => p.label);
  const saga = { id: 7, name: 'Night Trains' };

  it('is a film’s section, its first category and its saga, when the saga has a page', () => {
    const [first, last] = [video('First train', { saga, categories: ['drama', 'crime'] }), video('Last train', { saga })];
    expect(labels(placesOfVideo(first, [first, last]))).toEqual([strings.streaming.views.movies.label, strings.streaming.categories.crime, 'Night Trains']);
    // No category, and a saga of one film has no page
    expect(labels(placesOfVideo(last, [last]))).toEqual([strings.streaming.views.movies.label]);
    // The saga leads to its page, the others to a shelf
    const places = placesOfVideo(first, [first, last]);
    expect(places.map((p) => p.shelf?.category ?? p.saga)).toEqual(['all', 'crime', 7]);
  });

  it('is a clip’s section and its kind, and a series’ section and first category', () => {
    const clip = video('Coco Jamboo', { shelf: 'clip', clipKind: 'music', categories: ['music'] });
    expect(labels(placesOfVideo(clip, []))).toEqual([strings.streaming.views.clips.label, strings.clips.kinds.music]);
    expect(labels(placesOfVideo(video('Holiday', { shelf: 'clip' }), []))).toEqual([strings.streaming.views.clips.label]);
    expect(labels(placesOfSeries({ id: 's1', title: 'Dark', categories: ['drama', 'anime'], episodes: [] }))).toEqual([strings.streaming.views.series.label, strings.streaming.categories.anime]);
  });
});

describe('Streaming title pages', () => {
  it('opens a film on its title page, with Play and a way back', async () => {
    const user = await open('movies');
    await user.click(screen.getByRole('button', { name: /^Heat/ }));
    expect(screen.getByRole('heading', { name: 'Heat' })).toBeTruthy();
    // The facts are one line: the year, the length, the file
    expect(screen.getByText(/1995/)).toBeTruthy();
    expect(screen.getByRole('button', { name: strings.videos.play })).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.videos.allMovies }));
    expect(screen.getByRole('list', { name: strings.streaming.views.movies.label })).toBeTruthy();
  });

  it('shows the score as stars, and not the file name of a film that is known', async () => {
    const user = await open('movies');
    await user.click(screen.getByRole('button', { name: /^Heat/ }));
    expect(screen.getByRole('img', { name: strings.videos.ratingLabel('TMDB', '7.9') })).toBeTruthy();
    expect(screen.queryByText(/Heat \(1995\)\.mkv/)).toBeNull();
  });

  it('lets a film’s version be chosen', async () => {
    const user = await open('movies');
    await user.click(screen.getByRole('button', { name: /Ronin/ }));
    const pick = screen.getByRole('combobox', { name: strings.videos.versions(2) });
    expect(pick.textContent).toContain('4K');
    await user.click(pick);
    await user.click(screen.getByRole('option', { name: /720p · Unrated/ }));
    expect(screen.getByRole('combobox', { name: strings.videos.versions(2) }).textContent).toContain('720p');
    // The header says what the chosen one is
    expect(Array.from(document.querySelectorAll('.ps-title-header-badges .ps-media-badge'), (b) => b.textContent)).toContain('HD');
  });

  it('keeps a keyboard user’s place: Back takes focus on open, the tile gets it back after', async () => {
    const user = await open('movies');
    screen.getByRole('button', { name: /^Heat/ }).focus();
    await user.keyboard('{Enter}');
    expect(document.activeElement).toBe(screen.getByRole('button', { name: strings.videos.allMovies }));
    await user.keyboard('{Enter}');
    expect(document.activeElement).toBe(screen.getByRole('button', { name: /^Heat/ }));
  });

  it('opens a series on its first season, with its episodes and the other seasons to pick', async () => {
    const user = await open('series');
    const tiles = within(screen.getByRole('list', { name: strings.streaming.views.series.label })).getAllByRole('button');
    expect(tiles).toHaveLength(1);
    await user.click(tiles[0]);
    expect(screen.getByRole('heading', { name: 'Dark' })).toBeTruthy();
    expect(screen.getByText(new RegExp(strings.videos.seasons(2)))).toBeTruthy();
    expect(screen.getByRole('button', { name: strings.videos.playFrom(1, 1) })).toBeTruthy();
    const episodes = () => within(screen.getByRole('region', { name: /^Season|^Specials/ })).getAllByRole('listitem').map((li) => li.textContent);
    expect(episodes()[0]).toContain(strings.videos.episodeRow(1, 'Secrets'));
    expect(episodes()[1]).toContain(strings.videos.episodeRow(2, null));

    await user.click(screen.getByRole('combobox', { name: strings.videos.seasonLabel }));
    await user.click(screen.getByRole('option', { name: strings.videos.season(2) }));
    expect(episodes()).toHaveLength(1);
    expect(episodes()[0]).toContain('Beginnings and Endings');
  });

  it('shows a season as a row of pictures too, and remembers which way was picked', async () => {
    const user = await open('series');
    await user.click(within(screen.getByRole('list', { name: strings.streaming.views.series.label })).getAllByRole('button')[0]);
    const views = screen.getByRole('group', { name: strings.videos.episodeViews });
    expect(within(views).getByRole('button', { name: strings.videos.viewList }).getAttribute('aria-pressed')).toBe('true');
    await user.click(within(views).getByRole('button', { name: strings.videos.viewRow }));
    // The row: one card per episode of the season, named by its number and its own title; no list beside it
    // The menu above says which season: the row is headed by what it holds
    const row = screen.getByRole('region', { name: strings.watch.episodes });
    const cards = within(row).getAllByRole('button').filter((b) => b.className.includes('ps-episode-card'));
    expect(cards).toHaveLength(2);
    expect(cards[0].textContent).toContain('Secrets');
    expect(cards[0].textContent).toContain(strings.videos.episodeNumber(1));
    expect(cards[1].textContent).toContain(strings.videos.episodeNumber(2));
    expect(screen.queryAllByRole('listitem').filter((li) => li.closest('.mp-episodes'))).toHaveLength(0);
    expect(window.localStorage.getItem('pastelmedia_episode_view')).toBe('"row"');
  });
  it('opens an episode on its own page from its row, with Play and the episodes beside it', async () => {
    const user = await open('series');
    await user.click(within(screen.getByRole('list', { name: strings.streaming.views.series.label })).getAllByRole('button')[0]);
    await user.click(screen.getByRole('button', { name: new RegExp(strings.videos.episodeRow(1, 'Secrets')) }));
    // Its name, over its series, its season and its number; Back is its series
    expect(screen.getByRole('heading', { name: 'Secrets' })).toBeTruthy();
    expect(screen.getByText(strings.videos.episodeOf('Dark', strings.videos.season(1), strings.videos.episodeNumber(1)))).toBeTruthy();
    expect(screen.getByRole('button', { name: strings.videos.play })).toBeTruthy();
    // The first of its season: nothing before it (a special is not), the second after it
    expect(screen.getByRole('button', { name: strings.videos.previousEpisode })).toHaveProperty('disabled', true);
    await user.click(screen.getByRole('button', { name: strings.videos.nextEpisode }));
    // An episode with no name of its own is called by its number
    expect(screen.getByRole('heading', { name: strings.videos.episodeNumber(2) })).toBeTruthy();
    // The rest of its season is a row under it, this one marked; another opens from there
    const row = screen.getByRole('region', { name: strings.videos.moreOf(strings.videos.season(1)) });
    const cards = within(row).getAllByRole('button').filter((b) => b.className.includes('ps-episode-card'));
    expect(cards.map((c) => c.getAttribute('aria-current'))).toEqual([null, 'true']);
    await user.click(cards[0]);
    expect(screen.getByRole('heading', { name: 'Secrets' })).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.videos.nextEpisode }));
    await user.click(screen.getByRole('button', { name: strings.videos.nextEpisode }));
    expect(screen.getByRole('heading', { name: 'Beginnings and Endings' })).toBeTruthy();
    expect(screen.getByRole('button', { name: strings.videos.nextEpisode })).toHaveProperty('disabled', true);
    // Back is the series, on the season of the episode that was open
    await user.click(screen.getByRole('button', { name: 'Dark' }));
    expect(screen.getByRole('heading', { name: 'Dark' })).toBeTruthy();
    expect(screen.getByRole('combobox', { name: strings.videos.seasonLabel }).textContent).toContain(strings.videos.season(2));
  });

  it('lets an episode’s copy be chosen, each with what was watched of it', async () => {
    const user = await open('series');
    await user.click(within(screen.getByRole('list', { name: strings.streaming.views.series.label })).getAllByRole('button')[0]);
    // Its row is one row, and says it has two copies
    const row = screen.getByRole('button', { name: new RegExp(strings.videos.episodeRow(2, null)) });
    expect(row.textContent).toContain(strings.versions.copies(2));
    await user.click(row);
    const pick = () => screen.getByRole('combobox', { name: strings.videos.versions(2) });
    const badges = () => Array.from(document.querySelectorAll('.ps-title-header-badges .ps-media-badge'), (b) => b.textContent);
    expect(pick().textContent).toContain('4K');
    expect(badges()).toContain('4K');
    // The large copy is marked as watched; the small one is not
    await user.click(screen.getByRole('button', { name: strings.mine.markWatched }));
    expect(screen.getByRole('button', { name: strings.mine.markUnwatched })).toBeTruthy();
    await user.click(pick());
    await user.click(screen.getByRole('option', { name: /720p/ }));
    expect(badges()).toContain('HD');
    expect(screen.getByRole('button', { name: strings.mine.markWatched })).toBeTruthy();
    // Back at its series, the episode is watched: one of its copies was
    await user.click(screen.getByRole('button', { name: 'Dark' }));
    expect(screen.getByRole('button', { name: new RegExp(strings.videos.episodeRow(2, null)) }).textContent).toContain(strings.videos.watched);
    await user.click(screen.getByRole('button', { name: new RegExp(strings.videos.episodeRow(2, null)) }));
    await user.click(screen.getByRole('button', { name: strings.mine.markUnwatched }));
  });

  it('opens an episode from the row of pictures too', async () => {
    window.localStorage.setItem('pastelmedia_episode_view', '"row"');
    const user = await open('series');
    await user.click(within(screen.getByRole('list', { name: strings.streaming.views.series.label })).getAllByRole('button')[0]);
    const cards = within(screen.getByRole('region', { name: strings.watch.episodes })).getAllByRole('button').filter((b) => b.className.includes('ps-episode-card'));
    await user.click(cards[0]);
    expect(screen.getByRole('heading', { name: 'Secrets' })).toBeTruthy();
    window.localStorage.removeItem('pastelmedia_episode_view');
  });
});
