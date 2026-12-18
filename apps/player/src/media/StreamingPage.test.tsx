import { act, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it } from 'vitest';
import { strings } from '../strings';
import { recordPlay, resetHistory } from './history';
import { EMPTY_LIBRARY, type LibVideo, type Library } from './library';
import { createCollection, resetOrganise, setInCollection, updateCollection } from './organise';
import { OrganiseDialogs } from './OrganiseDialogs';
import { PlaybackProvider } from './playback';
import { resetSaved, setSaved } from './saved';
import { StreamingPage } from './StreamingPage';
import { createWatchlist, resetWatchlists } from './watchlists';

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

const heat = video('Heat', { year: 1995, duration: 10200, addedAt: 30, categories: ['crime', 'drama'], rating: 8.3, certification: 'R', width: 1920, height: 1080 });
const ronin = video('Ronin', { year: 1998, duration: 7300, addedAt: 20, categories: ['action', 'crime'], rating: 7.2, certification: 'R', width: 3840, height: 2160 });
const jamboo = video('Coco Jamboo', { year: 1996, duration: 215, addedAt: 10 });
const [e1, e2, e3] = [1, 2, 3].map((e) => video('Dark', { season: e < 3 ? 1 : 2, episode: e < 3 ? e : 1, duration: 3000, addedAt: 5 }));
const LIBRARY: Library = {
  ...EMPTY_LIBRARY,
  roots: ['D:/Videos'],
  movies: [heat, ronin, jamboo],
  series: [{ id: 's0', title: 'Dark', categories: ['anime', 'drama'], episodes: [e1, e2, e3] }],
};

const home = strings.streaming.home;
const row = (name: string) => screen.getByRole('region', { name });
const titles = (list: HTMLElement) => within(list).getAllByRole('button').filter((b) => b.classList.contains('ps-title-tile')).map((b) => b.querySelector('.ps-title-tile-title')?.textContent);
const shelf = (user: ReturnType<typeof userEvent.setup>, name: 'movies' | 'series' | 'clips') =>
  user.click(screen.getByRole('radio', { name: strings.streaming.views[name].label }));
const layout = (name: 'rows' | 'grid') => screen.getByRole('radio', { name: strings.streaming.layouts[name] });
/** A shelf as its grid: Movies and Series open on rows. */
const section = async (user: ReturnType<typeof userEvent.setup>, name: 'movies' | 'series' | 'clips') => {
  await shelf(user, name);
  if (name !== 'clips') await user.click(layout('grid'));
};
const regions = () => screen.getAllByRole('region').filter((r) => r.classList.contains('ps-media-row')).map((r) => within(r).getByRole('heading').textContent);

function open(library: Library = LIBRARY) {
  const user = userEvent.setup();
  const page = render(
    <PlaybackProvider>
      <OrganiseDialogs>
        <StreamingPage library={library} />
      </OrganiseDialogs>
    </PlaybackProvider>,
  );
  return Object.assign(user, { close: page.unmount });
}

beforeEach(() => {
  window.localStorage.clear();
  resetHistory();
  resetSaved();
  resetOrganise();
  resetWatchlists();
});

/** The Back button of the page that shows, and Forward beside it. */
const back = () => document.querySelector<HTMLButtonElement>('[data-back]')!;
const forward = () => screen.getByRole<HTMLButtonElement>('button', { name: 'Forward' });

describe('Streaming', () => {
  it('opens on Home: a banner, then what is new and what was never watched', () => {
    open();
    const banner = row(home.banner);
    expect(within(banner).getByText(home.reasons.new)).toBeTruthy();
    expect(within(banner).getByRole('heading', { name: 'Heat' })).toBeTruthy();
    expect(titles(row(home.newFilms))).toEqual(['Heat', 'Ronin']);
    expect(titles(row(home.newSeries))).toEqual(['Dark']);
    // No “Not watched yet” row (the user's, 2026-12-09): the Library has what was watched.
    expect(screen.queryByRole('region', { name: 'Not watched yet' })).toBeNull();
    expect(screen.queryByRole('region', { name: home.continuing })).toBeNull();
  });

  it('puts a film left part-way first; Details opens its page, and Back returns to Home', async () => {
    recordPlay(heat.path, 900, 10200, false, true);
    const user = open();
    expect(within(row(home.continuing)).getByRole('button', { name: /Heat.*left/ })).toBeTruthy();
    const banner = row(home.banner);
    expect(within(banner).getByText(home.reasons.continue)).toBeTruthy();
    expect(within(banner).getByRole('button', { name: strings.videos.resumeShort })).toBeTruthy();

    await user.click(within(banner).getByRole('button', { name: home.details }));
    expect(screen.getByRole('heading', { name: 'Heat' })).toBeTruthy();
    expect(screen.getByRole('button', { name: strings.videos.resume('15:00') })).toBeTruthy();
    expect(screen.getByRole('button', { name: strings.videos.startOver })).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.videos.backHome }));
    expect(document.activeElement).toBe(within(row(home.banner)).getByRole('button', { name: home.details }));
  });

  it('has no chips for what was watched (the Library has that), and keeps clips on their own shelf', async () => {
    recordPlay(heat.path, 900, 10200, false, true);
    recordPlay(ronin.path, 7300, 7300, true, true);
    const user = open();
    await section(user, 'movies');
    expect(titles(screen.getByRole('list', { name: strings.streaming.views.movies.label }))).toEqual(['Heat', 'Ronin']);
    for (const gone of ['Not watched', 'In progress', 'Watched']) expect(screen.queryByRole('radio', { name: gone })).toBeNull();

    await section(user, 'clips');
    expect(titles(screen.getByRole('list', { name: strings.streaming.views.clips.label }))).toEqual(['Coco Jamboo']);
  });

  it('shows a clip as its picture: the length at its corner, and its name, length and year inside it', async () => {
    const user = open();
    await section(user, 'clips');
    const tile = within(screen.getByRole('list', { name: strings.streaming.views.clips.label })).getByRole('button', { name: 'Coco Jamboo 3:35 · 1996' });
    expect(tile.className).toContain('ps-title-tile--wide');
    expect(tile.className).toContain('ps-title-tile--inside');
    expect(tile.querySelector('.ps-title-tile-badge')!.textContent).toBe('3:35');
    expect(tile.querySelector('.ps-title-tile-caption .ps-title-tile-subtitle')!.textContent).toBe('3:35 · 1996');
    // A film's tile keeps its name under its poster
    await section(user, 'movies');
    const film = within(screen.getByRole('list', { name: strings.streaming.views.movies.label })).getByRole('button', { name: /^Heat/ });
    expect(film.className).not.toContain('ps-title-tile--inside');
    expect(film.querySelector('.ps-title-tile-badge')).toBeNull();
  });

  it('sorts a shelf, by the order picked', async () => {
    const user = open();
    await section(user, 'movies');
    const films = () => titles(screen.getByRole('list', { name: strings.streaming.views.movies.label }));
    await user.click(screen.getByRole('button', { name: strings.lists.sortedBy(strings.streaming.sorts.az) }));
    await user.click(screen.getByRole('menuitemradio', { name: strings.streaming.sorts.year }));
    expect(films()).toEqual(['Ronin', 'Heat']);
  });

  it('narrows a shelf by a chip for each further filter, several values at once, and clears them', async () => {
    const user = open();
    await section(user, 'movies');
    const films = () => titles(screen.getByRole('list', { name: strings.streaming.views.movies.label }));
    // A resolution's row starts with its logo.
    const tick = (name: string) => user.click(screen.getByRole('menuitemcheckbox', { name: new RegExp(`^(\\S+ ?)?${name}`) }));
    // Both films are of the 1990s and rated R: those two filters have nothing to choose from
    expect(screen.queryByRole('button', { name: strings.browse.filters.decade })).toBeNull();
    expect(screen.queryByRole('button', { name: strings.browse.filters.age })).toBeNull();
    expect(screen.queryByRole('button', { name: strings.browse.clearFilters })).toBeNull();

    await user.click(screen.getByRole('button', { name: strings.browse.filters.picture }));
    await tick(strings.browse.pictures['4k']);
    expect(films()).toEqual(['Ronin']);
    // Another value of the same filter: either
    await tick(strings.browse.pictures.fhd);
    expect(films()).toEqual(['Heat', 'Ronin']);
    await user.keyboard('{Escape}');
    expect(screen.getByRole('button', { name: `${strings.browse.filters.picture}: ${strings.browse.pictures['4k']}, ${strings.browse.pictures.fhd}` })).toBeTruthy();
    // Another filter: both
    await user.click(screen.getByRole('button', { name: strings.browse.filters.score }));
    await tick(strings.browse.scores['8']);
    expect(films()).toEqual(['Heat']);
    await user.keyboard('{Escape}');

    await user.click(screen.getByRole('button', { name: strings.browse.clearFilters }));
    expect(films()).toEqual(['Heat', 'Ronin']);
    expect(screen.getByRole('button', { name: strings.browse.filters.picture })).toBeTruthy();
    // One series: nothing to narrow it by
    await section(user, 'series');
    expect(screen.queryByRole('button', { name: strings.browse.filters.score })).toBeNull();
  });

  it('keeps only what was saved with a chip, shown once the shelf has something saved', async () => {
    const user = open();
    await section(user, 'movies');
    const films = () => titles(screen.getByRole('list', { name: strings.streaming.views.movies.label }));
    expect(screen.queryByRole('button', { name: new RegExp(`^${strings.browse.saved}`) })).toBeNull();

    await act(() => setSaved('film', heat.id, true));
    const chip = screen.getByRole('button', { name: `${strings.browse.saved} 1` });
    expect(chip.getAttribute('aria-pressed')).toBe('false');
    await user.click(chip);
    expect(films()).toEqual(['Heat']);
    // Clear takes it off with the filters
    await user.click(screen.getByRole('button', { name: strings.browse.clearFilters }));
    expect(films()).toEqual(['Heat', 'Ronin']);
    // No series was saved: that shelf has no such chip
    await section(user, 'series');
    expect(screen.queryByRole('button', { name: new RegExp(`^${strings.browse.saved}`) })).toBeNull();
  });

  it('remembers how each shelf was narrowed, as it does its sort', async () => {
    await setSaved('film', ronin.id, true);
    await setSaved('film', heat.id, true);
    const categories = () => within(screen.getByRole('radiogroup', { name: strings.streaming.categoriesLabel }));
    const user = open();
    await section(user, 'movies');
    await user.click(screen.getByRole('radio', { name: 'Crime' }));
    await user.click(screen.getByRole('button', { name: `${strings.browse.saved} 2` }));
    await user.click(screen.getByRole('button', { name: strings.browse.filters.picture }));
    await user.click(screen.getByRole('menuitemcheckbox', { name: new RegExp(`^${strings.browse.pictureLogos['4k']}${strings.browse.pictures['4k']}`) }));
    await user.keyboard('{Escape}');
    user.close();

    const again = open();
    await section(again, 'movies');
    expect(screen.getByRole('radio', { name: 'Crime' }).getAttribute('aria-checked')).toBe('true');
    expect(screen.getByRole('button', { name: `${strings.browse.saved} 2` }).getAttribute('aria-pressed')).toBe('true');
    expect(screen.getByRole('button', { name: `${strings.browse.filters.picture}: ${strings.browse.pictures['4k']}` })).toBeTruthy();
    expect(titles(screen.getByRole('list', { name: strings.streaming.views.movies.label }))).toEqual(['Ronin']);
    // The other shelves were not narrowed
    await section(again, 'series');
    expect(categories().getByRole('radio', { name: strings.streaming.allCategories }).getAttribute('aria-checked')).toBe('true');
  });

  it('has rows for the best by score, for what was saved and for a category, whose See all opens the category’s page, or the shelf in that order', async () => {
    await setSaved('film', ronin.id, true);
    const user = open();
    expect(titles(row(home.topFilms))).toEqual(['Heat', 'Ronin']);
    expect(titles(row(home.saved))).toEqual(['Ronin']);
    expect(titles(row(home.films('Crime')))).toEqual(['Heat', 'Ronin']);
    // One series: no row of the best series, nor of a category of them
    expect(screen.queryByRole('region', { name: home.topSeries })).toBeNull();

    await user.click(within(row(home.films('Crime'))).getByRole('button', { name: 'See all' }));
    expect(screen.getByRole('heading', { name: 'Crime' })).toBeTruthy();
    expect(titles(screen.getByRole('list', { name: strings.streaming.allOf.movies }))).toEqual(['Heat', 'Ronin']);
    await user.click(back());
    expect(document.activeElement).toBe(within(row(home.films('Crime'))).getByRole('button', { name: 'See all' }));

    await user.click(within(row(home.topFilms)).getByRole('button', { name: 'See all' }));
    // The whole shelf, the best first
    expect(within(screen.getByRole('radiogroup', { name: strings.streaming.categoriesLabel })).getByRole('radio', { name: strings.streaming.allCategories }).getAttribute('aria-checked')).toBe('true');
    expect(titles(screen.getByRole('list', { name: strings.streaming.views.movies.label }))).toEqual(['Heat', 'Ronin']);
    expect(screen.getByRole('button', { name: strings.lists.sortedBy(strings.streaming.sorts.rating) })).toBeTruthy();
    // One step: Back, which says where it goes, has the focus, and returns to the row with the shelf's order as it was
    expect(document.activeElement).toBe(back());
    expect(screen.getByRole('button', { name: strings.nav.backTo(strings.streaming.views.home.label) })).toBe(back());
    await user.click(back());
    expect(document.activeElement).toBe(within(row(home.topFilms)).getByRole('button', { name: 'See all' }));
    await section(user, 'movies');
    expect(screen.getByRole('button', { name: strings.lists.sortedBy(strings.streaming.sorts.az) })).toBeTruthy();
  });

  it('opens Movies and Series on rows of their own, and no banner', async () => {
    const mystery = (title: string) => ({ id: title, title, categories: ['mystery'], episodes: [video(title, { season: 1, episode: 1, duration: 3000, addedAt: 3 })] });
    const saga = { id: 7, name: 'Night Trains' };
    const trains = [1, 2].map((i) => video(`Train ${i}`, { year: 1970 + i, duration: 6000, saga, categories: ['horror'] }));
    recordPlay(heat.path, 900, 10200, false, true);
    recordPlay(e1.path, 600, 3000, false, true);
    await setSaved('film', ronin.id, true);
    const rainy = await createCollection('Rainy day');
    await setInCollection([{ video: ronin }, { series: LIBRARY.series[0] }], rainy.id, true);
    await updateCollection(rainy.id, { pinned: true });
    const user = open({ ...LIBRARY, movies: [...LIBRARY.movies, ...trains], series: [...LIBRARY.series, mystery('Lost'), mystery('Alone')] });
    const words = strings.streaming.rows;

    await shelf(user, 'movies');
    // A row for every category with several films, the largest first and then by name
    expect(regions()).toEqual([home.continuing, words.added, words.saved, words.top, strings.sagas.row, 'Rainy day', 'Crime', 'Horror']);
    expect(titles(row(home.continuing))).toEqual(['Heat']);
    expect(titles(row('Rainy day'))).toEqual(['Ronin']);
    expect(screen.queryByRole('region', { name: home.banner })).toBeNull();
    expect(layout('rows').getAttribute('aria-checked')).toBe('true');
    // The order is the grid's
    expect(screen.queryByRole('button', { name: strings.lists.sortedBy(strings.streaming.sorts.az) })).toBeNull();

    await shelf(user, 'series');
    expect(regions()).toEqual([home.continuing, words.added, 'Mystery']);
    expect(titles(row(home.continuing))).toEqual(['Dark']);
  });

  it('shows the grid in the rows’ place once something narrows the shelf, or it is asked for, and keeps that', async () => {
    const user = open();
    const grid = () => screen.queryByRole('list', { name: strings.streaming.views.movies.label });
    const words = strings.streaming.rows;
    await shelf(user, 'movies');
    expect(grid()).toBeNull();
    // A category, a search: the grid, and the rows again without them
    const main = document.body.appendChild(document.createElement('div'));
    main.className = 'ps-app-shell-main';
    main.scrollTop = 900;
    await user.click(screen.getByRole('radio', { name: 'Action' }));
    expect(titles(grid()!)).toEqual(['Ronin']);
    // It starts at its top
    expect(main.scrollTop).toBe(0);
    main.remove();
    expect(layout('grid').getAttribute('aria-checked')).toBe('true');
    await user.click(layout('rows'));
    expect(row(words.added)).toBeTruthy();
    expect(screen.getByRole('radio', { name: strings.streaming.allCategories }).getAttribute('aria-checked')).toBe('true');
    await user.type(screen.getByRole('combobox'), 'heat');
    expect(titles(grid()!)).toEqual(['Heat']);
    await user.clear(screen.getByRole('combobox'));
    expect(grid()).toBeNull();

    // A row's See all is the grid this once: the section's own button starts it with its rows again
    await user.click(within(row(words.top)).getByRole('button', { name: 'See all' }));
    expect(titles(grid()!)).toEqual(['Heat', 'Ronin']);
    await shelf(user, 'movies');
    expect(grid()).toBeNull();
    expect(back()).toBeNull();

    // The switch is kept between visits, for this shelf alone
    await user.click(layout('grid'));
    user.close();
    const again = open();
    await shelf(again, 'movies');
    expect(grid()).toBeTruthy();
    await shelf(again, 'series');
    expect(row(words.added)).toBeTruthy();
  });

  it('has no rows, and no switch, for a shelf that has nothing to make them of', async () => {
    const user = open({ ...LIBRARY, movies: [video('Alone', { duration: 6000 })], series: [] });
    await shelf(user, 'movies');
    expect(titles(screen.getByRole('list', { name: strings.streaming.views.movies.label }))).toEqual(['Alone']);
    expect(screen.queryByRole('radio', { name: strings.streaming.layouts.rows })).toBeNull();
  });

  it('keeps a category’s page as it was left while a title opened from it shows', async () => {
    const user = open();
    await shelf(user, 'movies');
    await user.click(within(row('Crime')).getByRole('button', { name: 'See all' }));
    const grid = () => screen.getByRole('list', { name: strings.streaming.allOf.movies });
    expect(within(row(home.banner)).getByRole('heading', { name: 'Heat' })).toBeTruthy();
    expect(regions()).toEqual([strings.streaming.rows.added, strings.streaming.rows.top]);
    await user.click(screen.getByRole('button', { name: strings.browse.filters.picture }));
    await user.click(screen.getByRole('menuitemcheckbox', { name: new RegExp(strings.browse.pictures['4k']) }));
    await user.keyboard('{Escape}');
    expect(titles(grid())).toEqual(['Ronin']);

    await user.click(within(grid()).getByRole('button', { name: /^Ronin/ }));
    expect(back().textContent).toBe('Crime');
    await user.click(back());
    expect(titles(grid())).toEqual(['Ronin']);
    expect(document.activeElement).toBe(within(grid()).getByRole('button', { name: /^Ronin/ }));
    await user.click(back());
    expect(document.activeElement).toBe(within(row('Crime')).getByRole('button', { name: 'See all' }));
  });

  it('finds an episode by its own name from Home, and opens it on its page', async () => {
    const named = (episode: number, episodeTitle: string) => video('Lost', { season: 1, episode, episodeTitle, duration: 2500 });
    const [pilot, walkabout] = [named(1, 'Pilot'), named(4, 'Walkabout')];
    const user = open({ ...LIBRARY, series: [...LIBRARY.series, { id: 's1', key: 'lost', title: 'Lost', episodes: [pilot, walkabout] }] });
    await user.type(screen.getByRole('combobox'), 'walk');
    const found = row(strings.streaming.kinds.episode);
    const card = within(found).getByRole('button', { name: /Walkabout/ });
    expect(card.textContent).toContain('Lost');
    await user.click(card);
    expect(screen.getByRole('heading', { name: /Walkabout/ })).toBeTruthy();
  });

  it('sorts films by their score and by their length', async () => {
    const user = open();
    await section(user, 'movies');
    const films = () => titles(screen.getByRole('list', { name: strings.streaming.views.movies.label }));
    await user.click(screen.getByRole('button', { name: strings.lists.sortedBy(strings.streaming.sorts.az) }));
    await user.click(screen.getByRole('menuitemradio', { name: strings.streaming.sorts.year }));
    expect(films()).toEqual(['Ronin', 'Heat']);
    await user.click(screen.getByRole('button', { name: strings.lists.sortedBy(strings.streaming.sorts.year) }));
    await user.click(screen.getByRole('menuitemradio', { name: strings.streaming.sorts.rating }));
    expect(films()).toEqual(['Heat', 'Ronin']);
    await user.click(screen.getByRole('button', { name: strings.lists.sortedBy(strings.streaming.sorts.rating) }));
    await user.click(screen.getByRole('menuitemradio', { name: strings.streaming.sorts.length }));
    expect(films()).toEqual(['Heat', 'Ronin']);
  });

  it('gives a tile Play and a menu once the pointer is on it, beside the tile’s own button', async () => {
    const user = open();
    await section(user, 'movies');
    const grid = screen.getByRole('list', { name: strings.streaming.views.movies.label });
    const tile = within(grid).getByRole('button', { name: /^Heat/ });
    // Nothing of them is made before the pointer or the focus reaches the tile
    expect(within(grid).queryByRole('button', { name: strings.videos.playTitle('Heat') })).toBeNull();
    await user.hover(tile);
    const play = within(grid).getByRole('button', { name: strings.videos.playTitle('Heat') });
    expect(tile.contains(play)).toBe(false);
    expect(within(grid).queryByRole('button', { name: strings.videos.playTitle('Ronin') })).toBeNull();

    // The menu: watched, saved, a watchlist. Marking it watched shows on the tile, and the page stays the shelf
    await user.click(within(grid).getByRole('button', { name: strings.videos.episodeMenu('Heat') }));
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual([strings.videos.play, strings.mine.markWatched, strings.mine.save, strings.watchlists.addTo, strings.organise.labelsMenu, strings.organise.collectionsMenu]);
    await user.click(screen.getByRole('menuitem', { name: strings.mine.markWatched }));
    expect(await within(grid).findByRole('img', { name: 'Watched' })).toBeTruthy();
    expect(screen.getByRole('list', { name: strings.streaming.views.movies.label })).toBeTruthy();
    await user.click(within(grid).getByRole('button', { name: strings.videos.episodeMenu('Heat') }));
    expect(screen.getByRole('menuitem', { name: strings.mine.markUnwatched })).toBeTruthy();
    await user.keyboard('{Escape}');

    // A series' tile plays the episode it goes on with
    await section(user, 'series');
    const dark = within(screen.getByRole('list', { name: strings.streaming.views.series.label })).getByRole('button', { name: /^Dark/ });
    await user.hover(dark);
    expect(screen.getByRole('button', { name: strings.videos.playTitle('Dark') })).toBeTruthy();
    expect(screen.getByRole('button', { name: strings.videos.episodeMenu('Dark') })).toBeTruthy();
  });

  it('lets a title of Continue watching be opened, moved on by an episode, or put away, from its tile', async () => {
    recordPlay(e1.path, 600, 3000, false, true);
    const user = open();
    const continuing = () => row(home.continuing);
    await user.hover(within(continuing()).getByRole('button', { name: /^Dark/ }));
    await user.click(within(continuing()).getByRole('button', { name: strings.videos.episodeMenu('Dark') }));
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual([
      strings.videos.resumeShort, strings.mine.openTitle, strings.mine.markWatched, strings.mine.save, strings.watchlists.addTo, strings.organise.labelsMenu, strings.organise.collectionsMenu, strings.mine.hide,
    ]);
    // Watched is the episode's: the series goes on with the next one
    await user.click(screen.getByRole('menuitem', { name: strings.mine.markWatched }));
    expect(await within(continuing()).findByText(/S1 E2/)).toBeTruthy();

    // Its page, and Back to Home
    await user.hover(within(continuing()).getByRole('button', { name: /^Dark/ }));
    await user.click(within(continuing()).getByRole('button', { name: strings.videos.episodeMenu('Dark') }));
    await user.click(screen.getByRole('menuitem', { name: strings.mine.openTitle }));
    expect(screen.getByRole('heading', { name: 'Dark' })).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.videos.backHome }));
    expect(row(home.continuing)).toBeTruthy();
  });

  it('opens pages one over another: Back returns to the one under it, with the focus on what was opened', async () => {
    const saga = { id: 7, name: 'Night Trains' };
    const [first, last] = [video('First train', { year: 1971, duration: 6000, saga }), video('Last train', { year: 1975, duration: 6000, saga })];
    const user = open({ ...LIBRARY, movies: [...LIBRARY.movies, first, last] });
    const sagaTile = () => within(row(strings.sagas.row)).getByRole('button', { name: /Night Trains/ });
    const filmTile = () => within(screen.getByRole('list', { name: 'Night Trains' })).getByRole('button', { name: /^Last train/ });

    sagaTile().focus();
    await user.keyboard('{Enter}');
    expect(screen.getByRole('heading', { name: 'Night Trains' })).toBeTruthy();
    filmTile().focus();
    await user.keyboard('{Enter}');
    expect(screen.getByRole('heading', { name: 'Last train' })).toBeTruthy();

    // The saga is under the film: the film's Back names it, and the film's tile has the focus again
    expect(back().textContent).toBe('Night Trains');
    await user.click(back());
    expect(screen.getByRole('heading', { name: 'Night Trains' })).toBeTruthy();
    expect(document.activeElement).toBe(filmTile());
    // Home is under the saga
    expect(back().textContent).toBe(strings.videos.backHome);
    await user.click(back());
    expect(document.activeElement).toBe(sagaTile());
  });

  it('goes forward again to the page Back just left, until something new is opened', async () => {
    const saga = { id: 7, name: 'Night Trains' };
    const [first, last] = [video('First train', { year: 1971, duration: 6000, saga }), video('Last train', { year: 1975, duration: 6000, saga })];
    const user = open({ ...LIBRARY, movies: [...LIBRARY.movies, first, last] });
    const film = (name: RegExp) => within(screen.getByRole('list', { name: 'Night Trains' })).getByRole('button', { name });
    // Nothing is ahead on a first page, and it has no Back
    expect(forward().disabled).toBe(true);
    expect(back()).toBeNull();
    await user.click(within(row(strings.sagas.row)).getByRole('button', { name: /Night Trains/ }));
    await user.click(film(/^Last train/));
    expect(forward().disabled).toBe(true);

    await user.click(back());
    await user.click(forward());
    expect(screen.getByRole('heading', { name: 'Last train' })).toBeTruthy();
    // Back from a page that was returned to is where it was opened
    await user.click(back());
    expect(document.activeElement).toBe(film(/^Last train/));
    // Another film is opened: the one that was ahead is forgotten
    expect(forward().disabled).toBe(false);
    await user.click(film(/^First train/));
    expect(forward().disabled).toBe(true);

    // All the way back to Home, and forward from there
    await user.click(back());
    await user.click(back());
    expect(screen.getByRole('radio', { name: strings.streaming.views.home.label }).getAttribute('aria-checked')).toBe('true');
    await user.click(forward());
    expect(screen.getByRole('heading', { name: 'Night Trains' })).toBeTruthy();
    await user.click(forward());
    expect(screen.getByRole('heading', { name: 'First train' })).toBeTruthy();
  });

  it('links a title to where it belongs: its shelf, its category’s page, and Back from each returns to the title', async () => {
    const user = open();
    await user.click(within(row(home.banner)).getByRole('button', { name: home.details }));
    const links = () => within(screen.getByRole('navigation', { name: strings.nav.belongs }));
    const checked = (name: string) => screen.getByRole('radio', { name }).getAttribute('aria-checked');
    expect(links().getAllByRole('button').map((b) => b.textContent)).toEqual([strings.streaming.views.movies.label, strings.streaming.categories.crime]);
    // Its category: a page over the title's
    await user.click(links().getByRole('button', { name: strings.streaming.categories.crime }));
    expect(screen.getByRole('heading', { name: strings.streaming.categories.crime })).toBeTruthy();
    expect(back().textContent).toBe('Heat');
    await user.click(back());

    // Its section: the Movies shelf
    await user.click(links().getByRole('button', { name: strings.streaming.views.movies.label }));
    expect(checked(strings.streaming.views.movies.label)).toBe('true');
    expect(row(strings.streaming.rows.added)).toBeTruthy();
    // Back, a bare chevron here, says where it goes: the title. Its own Back is still Home
    expect(screen.getByRole('button', { name: strings.nav.backTo('Heat') })).toBe(back());
    await user.click(back());
    expect(screen.getByRole('heading', { name: 'Heat' })).toBeTruthy();
    expect(back().textContent).toBe(strings.videos.backHome);
    // Forward follows the link again
    await user.click(forward());
    expect(checked(strings.streaming.views.movies.label)).toBe('true');
    await user.click(back());
    await user.click(back());
    expect(checked(strings.streaming.views.home.label)).toBe('true');
    expect(back()).toBeNull();
  });

  it('opens a watchlist as a page like the others: a title opened from it names the list on its Back', async () => {
    await createWatchlist('Night', '', [{ kind: 'film', key: heat.id }]);
    const user = open();
    await user.click(screen.getByRole('radio', { name: strings.streaming.views.watchlists.label }));
    await user.click(screen.getByRole('button', { name: /Night/ }));
    expect(back().textContent).toBe(strings.streaming.views.watchlists.label);
    await user.click(screen.getByRole('button', { name: /^Heat/ }));
    expect(screen.getByRole('heading', { name: 'Heat' })).toBeTruthy();
    expect(back().textContent).toBe('Night');
    // Back at the list, the focus is on the title's row; back at the lists, on the list's tile
    await user.click(back());
    expect(screen.getByRole('heading', { name: 'Night' })).toBeTruthy();
    expect((document.activeElement as HTMLElement).dataset.tileId).toBe(`watch:film:${heat.id}`);
    await user.click(back());
    expect(document.activeElement).toBe(screen.getByRole('button', { name: /Night/ }));
  });

  it('gives a title a label from its tile’s menu, then narrows the shelf and the search by it, and opens the label’s page', async () => {
    const user = open();
    await section(user, 'movies');
    const grid = () => screen.getByRole('list', { name: strings.streaming.views.movies.label });
    // No title has a label yet: there is no such chip
    expect(screen.queryByRole('button', { name: strings.browse.filters.label })).toBeNull();
    await user.hover(within(grid()).getByRole('button', { name: /^Heat/ }));
    await user.click(within(grid()).getByRole('button', { name: strings.videos.episodeMenu('Heat') }));
    await user.click(screen.getByRole('menuitem', { name: strings.organise.labelsMenu }));
    const dialog = screen.getByRole('dialog', { name: strings.organise.labelsFor(strings.organise.one('Heat')) });
    // A name that is not there is made by typing it
    await user.type(within(dialog).getByPlaceholderText(strings.organise.findLabel), 'noir{Enter}');
    expect(await within(dialog).findByRole('checkbox', { name: /noir/, checked: true })).toBeTruthy();
    await user.click(within(dialog).getByRole('button', { name: strings.organise.done }));

    await user.click(screen.getByRole('button', { name: strings.browse.filters.label }));
    await user.click(screen.getByRole('menuitemcheckbox', { name: /^noir/ }));
    expect(titles(grid())).toEqual(['Heat']);
    await user.keyboard('{Escape}');
    await user.click(screen.getByRole('button', { name: strings.browse.clearFilters }));
    expect(titles(grid())).toEqual(['Heat', 'Ronin']);

    // The search finds the film by its label, and the label itself, which opens on its own page
    await user.type(screen.getByRole('combobox'), 'noi');
    expect(titles(grid())).toEqual(['Heat']);
    await user.click(screen.getByRole('option', { name: /noir/ }));
    expect(screen.getByRole('heading', { name: 'noir' })).toBeTruthy();
    expect(titles(screen.getByRole('list', { name: strings.streaming.kinds.film }))).toEqual(['Heat']);
    await user.click(screen.getByRole('button', { name: strings.videos.allMovies }));
    expect(screen.getByRole('list', { name: strings.streaming.views.movies.label })).toBeTruthy();
  });

  it('ticks several titles of a shelf and acts on them together', async () => {
    const user = open();
    await section(user, 'movies');
    const grid = () => screen.getByRole('list', { name: strings.streaming.views.movies.label });
    const tile = (name: RegExp) => within(grid()).getByRole('button', { name });
    const bar = () => screen.getByRole('group', { name: /selected$|^Select titles$/ });
    const count = () => within(bar()).getByRole('status').textContent;

    await user.click(screen.getByRole('button', { name: strings.organise.select }));
    expect(count()).toBe(strings.organise.selected(0));
    expect(within(bar()).getByRole('button', { name: strings.organise.labels })).toHaveProperty('disabled', true);
    // A click ticks the tile, and opens nothing; Shift takes the range
    await user.click(tile(/^Heat/));
    expect(tile(/^Heat/).getAttribute('aria-pressed')).toBe('true');
    expect(screen.queryByRole('heading', { name: 'Heat' })).toBeNull();
    await user.keyboard('{Shift>}');
    await user.click(tile(/^Ronin/));
    await user.keyboard('{/Shift}');
    expect(count()).toBe(strings.organise.selected(2));

    // A collection for both, made by typing its name
    await user.click(within(bar()).getByRole('button', { name: strings.organise.collectionsMenu }));
    const dialog = screen.getByRole('dialog', { name: strings.organise.collectionsFor(strings.videos.titles(2)) });
    await user.type(within(dialog).getByPlaceholderText(strings.organise.findCollection), 'Rainy day{Enter}');
    expect(await within(dialog).findByRole('checkbox', { name: /Rainy day/, checked: true })).toBeTruthy();
    await user.click(within(dialog).getByRole('button', { name: strings.organise.done }));
    // Watched, both
    await user.click(within(bar()).getByRole('button', { name: strings.organise.markWatched }));
    expect(await within(grid()).findAllByRole('img', { name: 'Watched' })).toHaveLength(2);

    // Escape leaves the selection: the tiles open their pages again
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('group', { name: /selected$|^Select titles$/ })).toBeNull();
    expect(tile(/Heat 1995$/).getAttribute('aria-pressed')).toBeNull();
    await user.click(screen.getByRole('button', { name: strings.browse.filters.collection }));
    expect(screen.getByRole('menuitemcheckbox', { name: /^Rainy day/ }).textContent).toContain('2');
  });

  it('shows a pinned collection as a row on Home, which opens its page', async () => {
    const rainy = await createCollection('Rainy day');
    await setInCollection([{ video: ronin }, { series: LIBRARY.series[0] }], rainy.id, true);
    const user = open();
    // Not pinned: no row of its own
    expect(screen.queryByRole('region', { name: 'Rainy day' })).toBeNull();
    await act(() => updateCollection(rainy.id, { pinned: true }));
    expect(titles(row('Rainy day'))).toEqual(['Ronin', 'Dark']);
    await user.click(within(row('Rainy day')).getByRole('button', { name: 'See all' }));
    expect(screen.getByRole('heading', { name: 'Rainy day' })).toBeTruthy();
    expect(screen.getByText(new RegExp(strings.organise.pinned))).toBeTruthy();
  });

  it('searches every shelf from Home, and one shelf from its own section', async () => {
    const user = open();
    await user.type(screen.getByRole('combobox', { name: strings.streaming.search }), 'co');
    expect(titles(row(strings.streaming.kinds.clip))).toEqual(['Coco Jamboo']);
    expect(screen.queryByRole('region', { name: home.banner })).toBeNull();
    expect(screen.queryByRole('region', { name: strings.streaming.kinds.film })).toBeNull();

    await user.clear(screen.getByRole('combobox', { name: strings.streaming.search }));
    await user.type(screen.getByRole('combobox', { name: strings.streaming.search }), 'ron');
    expect(titles(row(strings.streaming.kinds.film))).toEqual(['Ronin']);
    await section(user, 'movies');
    expect(titles(screen.getByRole('list', { name: strings.streaming.views.movies.label }))).toEqual(['Ronin']);
  });

  it('goes on with a series at its next episode', async () => {
    recordPlay(e1.path, 3000, 3000, true, true);
    recordPlay(e2.path, 600, 3000, false, true);
    const user = open();
    await section(user, 'series');
    await user.click(screen.getByRole('button', { name: /Dark/ }));
    expect(screen.getByRole('button', { name: strings.videos.resumeFrom(1, 2) })).toBeTruthy();
    const episodes = within(screen.getByRole('region', { name: strings.videos.season(1) })).getAllByRole('listitem').map((li) => li.textContent);
    expect(episodes[0]).toContain(strings.videos.watched);
    expect(episodes[1]).toContain('left');
  });

  it('groups films and series by category, as tabs, and remembers one for each', async () => {
    const user = open();
    const tabs = () => screen.getByRole('radiogroup', { name: strings.streaming.categoriesLabel });
    const names = () => within(tabs()).getAllByRole('radio').map((r) => r.textContent);
    const shown = () => titles(document.querySelector('.ps-title-grid, .mp-parts') as HTMLElement);
    expect(screen.queryByRole('radiogroup', { name: strings.streaming.categoriesLabel })).toBeNull();
    await section(user, 'movies');
    expect(names()).toEqual(['All', 'Action', 'Crime', 'Drama']);
    await user.click(within(tabs()).getByRole('radio', { name: 'Drama' }));
    expect(shown()).toEqual(['Heat']);
    await section(user, 'series');
    expect(names()).toEqual(['All', 'Anime', 'Drama']);
    await section(user, 'movies');
    expect(within(tabs()).getByRole('radio', { name: 'Drama' }).getAttribute('aria-checked')).toBe('true');
    await user.click(within(tabs()).getByRole('radio', { name: 'All' }));
    expect(shown()).toEqual(['Heat', 'Ronin']);
    // Clips have none
    await section(user, 'clips');
    expect(screen.queryByRole('radiogroup', { name: strings.streaming.categoriesLabel })).toBeNull();
  });
});
