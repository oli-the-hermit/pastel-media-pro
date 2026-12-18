import { useMemo } from 'react';
import { FilterMenu, FilterToggle, MediaBadge, TextButton } from '@pastel-studio/react';
import { strings } from '../strings';
import { FILTER_KEYS, NO_FILTERS, anyFilter, filterOptions, folderOf, narrow, offered, type FilterKey, type FilterOption, type Filterable, type Filters, type ShelfView } from './browse';
import type { Play } from './history';
import type { LibSeries, LibVideo } from './library';
import { collectionsOf, labelsOf, useOrganise, type OrgTitle, type Organised } from './organise';
import { filmSaved, isSaved, seriesKey, useSaved } from './saved';
import { sortSeries, sortVideos, type VideoSort } from './streaming';

type History = ReadonlyMap<string, Play>;
type Logo = keyof typeof strings.browse.pictureLogos;

/** What the narrowing of a kind of title needs to know of it. */
interface Kind<T extends Filterable> {
  saved: (saved: ReturnType<typeof useSaved>, title: T) => boolean;
  title: (title: T) => OrgTitle;
  sort: (titles: T[], sort: VideoSort, history: History) => T[];
}
const VIDEOS: Kind<LibVideo> = { saved: filmSaved, title: (video) => ({ video }), sort: sortVideos };
const SERIES: Kind<LibSeries> = { saved: (saved, s) => isSaved(saved, 'series', seriesKey(s)), title: (series) => ({ series }), sort: sortSeries };

/** A title's own labels, and the names of the collections it is in. */
export const ownOf = (org: Organised, title: OrgTitle) => ({ label: labelsOf(org, title), collection: collectionsOf(org, title).map((c) => c.name) });

/** Titles as a grid shows them, and what its filters offer. */
export interface Narrowed<T> {
  titles: T[];
  /** How many of them were saved, before the filters: whether the chip is worth showing. */
  saved: number;
  choices: Record<FilterKey, FilterOption[]>;
  /** Of the filters that were chosen, what is still offered. */
  chosen: Filters;
}

/**
 * Titles narrowed by a view (only what was saved, then its filters; its category is the caller's), in an order.
 * Without a view they are only put in order: a search that lists several kinds narrows none of them. With `folders`
 * the videos are narrowed by the folder they are in, too.
 */
function useNarrowed<T extends LibVideo | LibSeries>(kind: Kind<T>, titles: T[], view: ShelfView | null, sort: VideoSort, history: History, folders = false): Narrowed<T> {
  const saved = useSaved();
  const org = useOrganise();
  const own = useMemo(() => (t: T) => ({ ...ownOf(org, kind.title(t)), folder: folders && 'path' in t ? [folderOf(t.path)].filter(Boolean) : [] }), [org, kind, folders]);
  const on = view !== null;
  const kept = useMemo(() => (on ? titles.filter((t) => kind.saved(saved, t)) : []), [on, kind, titles, saved]);
  const listed = view?.saved ? kept : titles;
  const asking = view?.filters ?? NO_FILTERS;
  const choices = useMemo(() => filterOptions(on ? listed : [], asking, own), [on, listed, asking, own]);
  const chosen = useMemo(() => offered(asking, choices), [asking, choices]);
  const shown = useMemo(() => kind.sort(narrow(listed, chosen, own), sort, history), [kind, listed, chosen, own, sort, history]);
  return { titles: shown, saved: kept.length, choices, chosen };
}
export const useNarrowedVideos = (titles: LibVideo[], view: ShelfView | null, sort: VideoSort, history: History, folders = false) => useNarrowed(VIDEOS, titles, view, sort, history, folders);
export const useNarrowedSeries = (titles: LibSeries[], view: ShelfView | null, sort: VideoSort, history: History) => useNarrowed(SERIES, titles, view, sort, history);

/** Whether a view leaves anything out, whatever its category. */
export const narrows = (view: ShelfView, chosen: Filters) => view.saved || anyFilter(chosen);

// Each resolution with its logo before its words.
const optionsOf = (key: FilterKey, options: FilterOption[]) =>
  key === 'picture' ? options.map((o) => ({ ...o, icon: <MediaBadge>{strings.browse.pictureLogos[o.value as Logo] ?? o.label}</MediaBadge> })) : options;

/** The chips that narrow a grid: Saved (once something is), one per filter that has something to choose from, and Clear. */
export function NarrowingChips({ of: { saved, choices, chosen }, view, onView }: { of: Omit<Narrowed<unknown>, 'titles'>; view: ShelfView; onView: (change: Partial<ShelfView>) => void }) {
  return (
    <>
      {saved > 0 || view.saved ? <FilterToggle label={strings.browse.saved} count={saved} pressed={view.saved} onChange={(on) => onView({ saved: on })} /> : undefined}
      {FILTER_KEYS.filter((key) => choices[key].length > 0).map((key) => (
        <FilterMenu
          key={key}
          label={strings.browse.filters[key]}
          options={optionsOf(key, choices[key])}
          value={chosen[key]}
          onChange={(values) => onView({ filters: { ...chosen, [key]: values } })}
        />
      ))}
      {narrows(view, chosen) ? (
        <TextButton aria-label={strings.browse.clearFilters} onClick={() => onView({ saved: false, filters: NO_FILTERS })}>
          {strings.browse.clear}
        </TextButton>
      ) : undefined}
    </>
  );
}
