import { forwardRef, useMemo, type ReactNode } from 'react';
import { Button, FilterMenu, FilterToggle, IconButton, IconClose, IconFilter, MediaBadge, Select, Switch, TextButton } from '@pastel-studio/react';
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

type Choices = Omit<Narrowed<unknown>, 'titles'>;

/** What a shelf is of, one at a time, first among its filters: a genre, a kind of clip, a group of upright videos. */
export interface CategoryChoice {
  label: string;
  /** Every one but "all"; `all` is what that is called. */
  options: { value: string; label: string; count?: number }[];
  all: string;
  /** `all` when none is chosen. */
  value: string;
}

interface FilterProps {
  of: Choices;
  view: ShelfView;
  onView: (change: Partial<ShelfView>) => void;
  category?: CategoryChoice;
}

const CLEARED: Partial<ShelfView> = { category: 'all', saved: false, filters: NO_FILTERS };

/** What is in use, one by one, each with how to take it off. */
function inUse({ of: { choices, chosen }, view, category }: Omit<FilterProps, 'onView'>): { key: string; label: string; without: Partial<ShelfView> }[] {
  const kind = category?.options.find((o) => o.value === category.value);
  return [
    ...(kind ? [{ key: 'category', label: kind.label, without: { category: 'all' } }] : []),
    ...(view.saved ? [{ key: 'saved', label: strings.browse.saved, without: { saved: false } }] : []),
    ...FILTER_KEYS.flatMap((key) =>
      chosen[key].map((value) => ({
        key: `${key}:${value}`,
        label: choices[key].find((o) => o.value === value)?.label ?? value,
        without: { filters: { ...chosen, [key]: chosen[key].filter((v) => v !== value) } },
      })),
    ),
  ];
}

/** Opens and closes the filters beside the titles; it says how many are in use. */
export const FiltersButton = forwardRef<HTMLButtonElement, Omit<FilterProps, 'onView'> & { open: boolean; onOpen: (open: boolean) => void }>(({ of, view, category, open, onOpen }, ref) => {
  const n = inUse({ of, view, category }).length;
  return (
    <Button
      ref={ref}
      variant={open ? 'tonal' : 'secondary'}
      icon={<IconFilter size={18} />}
      trailingIcon={n > 0 ? <span className="mp-count">{n}</span> : undefined}
      aria-label={strings.browse.open(n)}
      aria-expanded={open}
      onClick={() => onOpen(!open)}
    >
      {strings.browse.title}
    </Button>
  );
});
FiltersButton.displayName = 'FiltersButton';

/** The filters in use, over the titles while the column is closed: a press takes one off. */
export function ChosenFilters({ onView, ...props }: FilterProps) {
  const used = inUse(props);
  if (used.length === 0) return null;
  return (
    <>
      {used.map(({ key, label, without }) => (
        <FilterToggle
          key={key}
          className="mp-chosen"
          pressed
          aria-pressed={undefined}
          aria-label={strings.browse.remove(label)}
          label={label}
          icon={<IconClose size={14} />}
          onChange={() => onView(without)}
        />
      ))}
      <TextButton onClick={() => onView(CLEARED)}>{strings.browse.clear}</TextButton>
    </>
  );
}

/** More choices than this are a list that opens, with its own search, not chips. */
const CHIPS_MAX = 12;
/** A genre is one of many: over this many they are a list. */
const KINDS_MAX = 8;

function Part({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="mp-panel-part" role="group" aria-label={label}>
      <h3 className="mp-panel-label">{label}</h3>
      {children}
    </div>
  );
}

/**
 * The filters of a shelf, in a column beside its titles (ux.md §6, 2026-12-20): only what was saved, the genre (or the
 * kind of clip, or the group), then each filter that has something to choose from, several values of each at once.
 * Every change shows at once; a value that would leave nothing can't be pressed, and stays where it is.
 */
export function FilterPanel({ of, view, onView, category, onClose }: FilterProps & { onClose: () => void }) {
  const { saved, choices, chosen } = of;
  const kinds = category && category.options.length > 0 ? category : undefined;
  const keys = FILTER_KEYS.filter((key) => choices[key].length > 0);
  const pick = (value: string) => onView({ category: value });
  return (
    <div className="mp-filters">
      <header className="mp-panel-head">
        <h2>{strings.browse.title}</h2>
        {inUse({ of, view, category }).length > 0 ? <TextButton onClick={() => onView(CLEARED)}>{strings.browse.clear}</TextButton> : undefined}
        <IconButton size="sm" label={strings.browse.close} onClick={onClose}>
          <IconClose size={18} />
        </IconButton>
      </header>
      {saved > 0 || view.saved ? <Switch label={strings.browse.onlySaved} checked={view.saved} onChange={(on) => onView({ saved: on })} /> : undefined}
      {kinds ? (
        <Part label={kinds.label}>
          {kinds.options.length > KINDS_MAX ? (
            <Select
              ariaLabel={kinds.label}
              value={kinds.value}
              options={[{ value: 'all', label: kinds.all }, ...kinds.options.map((o) => ({ value: o.value, label: o.label, meta: o.count }))]}
              onChange={pick}
            />
          ) : (
            <div className="mp-chips">
              {kinds.options.map((o) => (
                <FilterToggle key={o.value} label={o.label} pressed={o.value === kinds.value} onChange={(on) => pick(on ? o.value : 'all')} />
              ))}
            </div>
          )}
        </Part>
      ) : undefined}
      {keys.map((key) => {
        const set = (values: string[]) => onView({ filters: { ...chosen, [key]: values } });
        // Each resolution with its logo before its words, unless they are the same ("SD").
        const badge = (o: FilterOption) => {
          const logo = key === 'picture' ? strings.browse.pictureLogos[o.value as Logo] : undefined;
          return logo && logo !== o.label ? <MediaBadge>{logo}</MediaBadge> : undefined;
        };
        return (
          <Part key={key} label={strings.browse.filters[key]}>
            <div className="mp-chips">
              {choices[key].length > CHIPS_MAX ? (
                <FilterMenu label={strings.browse.filters[key]} options={choices[key].map((o) => ({ ...o, icon: badge(o) }))} value={chosen[key]} onChange={set} />
              ) : (
                choices[key].map((o) => {
                  const on = chosen[key].includes(o.value);
                  return (
                    <FilterToggle
                      key={o.value}
                      label={o.label}
                      icon={badge(o)}
                      pressed={on}
                      disabled={!on && o.count === 0}
                      onChange={() => set(choices[key].map((c) => c.value).filter((v) => (v === o.value ? !on : chosen[key].includes(v))))}
                    />
                  );
                })
              )}
            </div>
          </Part>
        );
      })}
      {keys.length === 0 && !kinds && saved === 0 && !view.saved ? <p className="mp-note">{strings.browse.none}</p> : undefined}
    </div>
  );
}
