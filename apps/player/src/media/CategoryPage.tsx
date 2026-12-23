import { useMemo, useRef, useState } from 'react';
import { BrowseLayout, CardHeader, IconSearch, Toolbar } from '@pastel-studio/react';
import { strings } from '../strings';
import { NO_VIEW, type ShelfView } from './browse';
import type { Play } from './history';
import { ChosenFilters, FilterPanel, FiltersButton, useNarrowedSeries, useNarrowedVideos } from './narrowing';
import type { OrgTitle } from './organise';
import { PageNav } from './PageNav';
import { useSaved } from './saved';
import { SelectionActions, useSelecting } from './Selecting';
import { Nothing } from './States';
import { SERIES_SORTS, VIDEO_SORTS, buildCategory, categoryName, hiddenOf, shelfOf, type Shelves, type VideoSort } from './streaming';
import { ContinueRow, SagasRow, TilesRow, TitleBanner, ofFilms, ofSeries, type OpenTitle } from './TitleRows';
import { SeriesGrid, VideoGrid } from './VideoPages';
import { ViewButton } from './ViewButton';

/** How a category's page was left: the suggestion in view, and how its grid is narrowed and sorted. */
export interface CategoryState {
  hero: number;
  view: ShelfView;
  sort: VideoSort;
}
export const NEW_CATEGORY: CategoryState = { hero: 0, view: NO_VIEW, sort: 'az' };

/**
 * A category's own page, of films or of series (ux.md §6, Plan 7's Round J): its name, a banner with a few of its
 * titles, the rows Home has (Continue watching, what was added last, the best by score, its sagas), then everything
 * in it as a shelf's grid, with a shelf's filters and orders.
 */
export function CategoryPage({ shelf, category, shelves, history, state, onState, onOpen, onSaga, onBack, backLabel }: {
  shelf: 'movies' | 'series';
  category: string;
  shelves: Shelves;
  history: ReadonlyMap<string, Play>;
  /** Kept by the pages this one is of, so it is as it was when a title opened from it closes. */
  state: CategoryState;
  onState: (change: Partial<CategoryState>) => void;
  onOpen: OpenTitle;
  onSaga: (id: number, tileId: string) => void;
  onBack: () => void;
  backLabel: string;
}) {
  const saved = useSaved();
  const films = shelf === 'movies';
  const all = useMemo(() => shelfOf(shelves, shelf, category), [shelves, shelf, category]);
  const home = useMemo(() => buildCategory(shelves, shelf, category, history, hiddenOf(saved)), [shelves, shelf, category, history, saved]);
  const { view, sort } = state;
  const ofVideos = useNarrowedVideos(all.films, films ? view : null, sort, history);
  const ofShows = useNarrowedSeries(all.series, films ? null : view, sort, history);
  const shown = useMemo<OrgTitle[]>(() => [...ofVideos.titles.map((video) => ({ video })), ...ofShows.titles.map((series) => ({ series }))], [ofVideos.titles, ofShows.titles]);
  const selecting = useSelecting(shown);
  const [filtersOpen, setFiltersOpen] = useState(false);
  const filtersButton = useRef<HTMLButtonElement>(null);
  const filters = { of: films ? ofVideos : ofShows, view, onView: (change: Partial<ShelfView>) => onState({ view: { ...view, ...change } }) };
  const name = categoryName(category);
  const label = strings.streaming.allOf[shelf];
  const words = strings.streaming.rows;
  const row = { history, onOpen };
  return (
    <div className="mp-page">
      <PageNav backLabel={backLabel} onBack={onBack} />
      <CardHeader overline={strings.streaming.views[shelf].label} title={name} subtitle={strings.videos.titles(all.films.length + all.series.length)} />
      <div className="mp-home">
        <TitleBanner picks={home.hero} history={history} index={state.hero} onIndex={(hero) => onState({ hero })} onOpen={onOpen} />
        <ContinueRow picks={home.continuing} {...row} />
        <TilesRow row="new" title={words.added} titles={films ? ofFilms(home.newFilms) : ofSeries(home.newSeries)} {...row} />
        <TilesRow row="top" title={words.top} titles={films ? ofFilms(home.topFilms) : ofSeries(home.topSeries)} {...row} />
        <SagasRow sagas={home.sagas} onSaga={onSaga} />
        <section className="mp-section" aria-label={label}>
          <h2 className="mp-heading-sm">{label}</h2>
          <BrowseLayout
            bare
            className="mp-category-grid"
            label={label}
            toolbar={
              <div className="mp-toolbar-line">
                <div className="mp-found">
                  <p className="mp-found-count">{strings.streaming.counts[shelf](shown.length)}</p>
                  {filtersOpen ? undefined : <ChosenFilters {...filters} />}
                </div>
                <Toolbar label={strings.streaming.controls} className="mp-toolbar-end">
                  <FiltersButton ref={filtersButton} {...filters} open={filtersOpen} onOpen={setFiltersOpen} />
                  <ViewButton
                    sort={{ orders: films ? VIDEO_SORTS : SERIES_SORTS, labels: strings.streaming.sorts, value: sort, onChange: (order) => onState({ sort: order }) }}
                    selecting={shown.length > 0 ? selecting : undefined}
                  />
                </Toolbar>
              </div>
            }
            asideLabel={strings.browse.title}
            aside={
              filtersOpen ? (
                <FilterPanel
                  {...filters}
                  onClose={() => {
                    setFiltersOpen(false);
                    filtersButton.current?.focus();
                  }}
                />
              ) : undefined
            }
          >
            {shown.length === 0 ? (
              <Nothing size="page" icon={<IconSearch />} title={strings.streaming.nothingFound('')} />
            ) : films ? (
              <VideoGrid videos={ofVideos.titles} history={history} label={label} onOpen={(v) => onOpen({ kind: 'video', id: v.id }, v.id)} selecting={selecting} />
            ) : (
              <SeriesGrid series={ofShows.titles} history={history} label={label} onOpen={(s) => onOpen({ kind: 'series', id: s.id }, s.id)} selecting={selecting} />
            )}
          </BrowseLayout>
        </section>
      </div>
      <SelectionActions selecting={selecting} />
    </div>
  );
}
