import { useMemo } from 'react';
import { strings } from '../strings';
import { GenresRow } from './GenreTiles';
import type { Play } from './history';
import { useSaved } from './saved';
import { buildHome, categoryName, hiddenOf, shelfOf, type Home, type Shelves } from './streaming';
import { ContinueRow, PinnedRows, SagasRow, TilesRow, TitleBanner, ofFilms, ofSeries, useSavedTitles, type OpenTitle, type SeeAll } from './TitleRows';

type History = ReadonlyMap<string, Play>;

/** What the rows' titles open: a title's page, a saga's, a collection's, and what is behind a row's "See all". */
export interface RowsOpen {
  onOpen: OpenTitle;
  /** Opens a saga's page; the tile the focus returns to when it closes. */
  onSaga: (id: number, tileId: string) => void;
  /** Opens one of the person's own collections on its page. */
  onCollection: (id: number, from: string) => void;
  onSeeAll: SeeAll;
}

/**
 * Streaming's Home: a banner of a few titles (what was left part-way, what is new, what waits), then rows:
 * Continue watching, what was added last, the person's pinned collections, what was saved, the best by score, the
 * sagas, and a row per category several films or series are of. A tile of Continue watching plays at once, where it
 * was left; every other tile opens its title's page. A row that is the start of a shelf has "See all".
 */
export function StreamingHome({ shelves, history, hero, onHero, onOpen, onSaga, onSeeAll, onCollection }: RowsOpen & {
  shelves: Shelves;
  history: History;
  /** The banner's suggestion in view, kept by the page so it is still there after a title's page closes. */
  hero: number;
  onHero: (index: number) => void;
}) {
  const saved = useSaved();
  const home = useMemo(() => buildHome(shelves, history, hiddenOf(saved)), [shelves, history, saved]);
  const kept = useSavedTitles(shelves);
  const words = strings.streaming.home;
  const row = { history, onOpen };
  return (
    <div className="mp-home">
      <TitleBanner picks={home.hero} history={history} index={hero} onIndex={onHero} onOpen={onOpen} />
      <ContinueRow picks={home.continuing} {...row} />
      <TilesRow row="new-films" title={words.newFilms} titles={ofFilms(home.newFilms)} {...row} onSeeAll={(from) => onSeeAll('movies', { sort: 'added' }, from)} />
      <TilesRow row="new-series" title={words.newSeries} titles={ofSeries(home.newSeries)} {...row} onSeeAll={(from) => onSeeAll('series', { sort: 'added' }, from)} />
      <PinnedRows shelves={shelves} {...row} onCollection={onCollection} />
      <TilesRow row="saved" title={words.saved} titles={kept} {...row} />
      <TilesRow row="top-films" title={words.topFilms} titles={ofFilms(home.topFilms)} {...row} onSeeAll={(from) => onSeeAll('movies', { sort: 'rating' }, from)} />
      <TilesRow row="top-series" title={words.topSeries} titles={ofSeries(home.topSeries)} {...row} onSeeAll={(from) => onSeeAll('series', { sort: 'rating' }, from)} />
      <SagasRow sagas={home.sagas} onSaga={onSaga} />
      {home.genres.map(({ category, films }) => (
        <TilesRow key={`films-${category}`} row={`films-${category}`} title={words.films(categoryName(category))} titles={ofFilms(films)} {...row} onSeeAll={(from) => onSeeAll('movies', { category }, from)} />
      ))}
      {home.seriesGenres.map(({ category, series }) => (
        <TilesRow key={`series-${category}`} row={`series-${category}`} title={words.series(categoryName(category))} titles={ofSeries(series)} {...row} onSeeAll={(from) => onSeeAll('series', { category }, from)} />
      ))}
    </div>
  );
}

/**
 * What Movies and Series open on (ux.md §6, Plan 10's Round Y): rows of that shelf alone, without a banner: Continue
 * watching, the genres as pictures, what was added last, what was saved, the best by score, on Movies the sagas and the pinned collections,
 * then a row for every category several titles are of, the largest first. `home` is `buildShelf`'s.
 */
export function ShelfRows({ shelf, home, shelves, history, onOpen, onSaga, onCollection, onSeeAll }: RowsOpen & {
  shelf: 'movies' | 'series';
  home: Home;
  shelves: Shelves;
  history: History;
}) {
  const only = useMemo(() => shelfOf(shelves, shelf), [shelves, shelf]);
  const kept = useSavedTitles(only);
  const words = strings.streaming.rows;
  const row = { history, onOpen };
  const films = shelf === 'movies';
  const categories = films ? home.genres.map((g) => ({ category: g.category, titles: ofFilms(g.films) })) : home.seriesGenres.map((g) => ({ category: g.category, titles: ofSeries(g.series) }));
  return (
    <div className="mp-home">
      <ContinueRow picks={home.continuing} {...row} />
      <GenresRow shelf={shelf} titles={films ? only.films : only.series} onOpen={(category, from) => onSeeAll(shelf, { category }, from)} />
      <TilesRow row="new" title={words.added} titles={films ? ofFilms(home.newFilms) : ofSeries(home.newSeries)} {...row} onSeeAll={(from) => onSeeAll(shelf, { sort: 'added' }, from)} />
      <TilesRow row="saved" title={words.saved} titles={kept} {...row} onSeeAll={(from) => onSeeAll(shelf, { saved: true }, from)} />
      <TilesRow row="top" title={words.top} titles={films ? ofFilms(home.topFilms) : ofSeries(home.topSeries)} {...row} onSeeAll={(from) => onSeeAll(shelf, { sort: 'rating' }, from)} />
      <SagasRow sagas={home.sagas} onSaga={onSaga} />
      {films ? <PinnedRows shelves={only} {...row} onCollection={onCollection} /> : undefined}
      {categories.map(({ category, titles }) => (
        <TilesRow key={category} row={`category-${category}`} title={categoryName(category)} titles={titles} {...row} onSeeAll={(from) => onSeeAll(shelf, { category }, from)} />
      ))}
    </div>
  );
}
