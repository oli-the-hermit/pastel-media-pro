/**
 * What a shelf of films or series is narrowed by, beside what was watched and the category: the decade, the score,
 * the picture and the age rating, and the person's own labels and collections, several values of each at once; and
 * how a shelf was last narrowed, kept between visits. No React here: plain functions, tested on their own.
 */
import { strings } from '../strings';
import { lines } from './import/filters';

export type FilterKey = 'decade' | 'score' | 'picture' | 'age' | 'channel' | 'folder' | 'label' | 'collection';
export const FILTER_KEYS: FilterKey[] = ['decade', 'score', 'picture', 'age', 'channel', 'folder', 'label', 'collection'];
/** The values chosen of each filter; none of one narrows nothing by it. */
export type Filters = Record<FilterKey, string[]>;
export const NO_FILTERS: Filters = { decade: [], score: [], picture: [], age: [], channel: [], folder: [], label: [], collection: [] };

/**
 * A title's own labels and the collections it is in, by name: they are kept apart from the library (organise.ts). And
 * its folder's name, on the shelves that are narrowed by folder (the upright videos'): a film is in a folder of its own.
 */
export type Own<T> = (title: T) => { label: string[]; collection: string[]; folder?: string[] };

/** The name of the folder a file is in. */
export const folderOf = (path: string): string => path.split(/[\\/]/).slice(-2, -1)[0] ?? '';

interface Picture {
  width?: number | null;
  height?: number | null;
  hdr?: string | null;
}

/** What of a title the filters go by. A film has a picture, each of its versions its own; a series has none. */
export interface Filterable extends Picture {
  year?: number | null;
  rating?: number | null;
  certification?: string | null;
  /** Who put a downloaded video online. */
  channel?: string | null;
  versions?: Picture[];
}

export interface FilterOption {
  value: string;
  label: string;
  /** How many titles it would leave, with the other filters as they are. */
  count: number;
}

const SCORES = ['8', '7', '6', 'low'] as const;
const PICTURES = ['4k', 'fhd', 'hd', 'sd', 'hdr'] as const;
/** The United States' ratings in their own order; another country's are sorted by their numbers and letters. */
const AGES = ['G', 'PG', 'PG-13', 'R', 'NC-17', 'NR', 'TV-Y', 'TV-Y7', 'TV-G', 'TV-PG', 'TV-14', 'TV-MA'];

function scoreOf(rating: number | null | undefined): string | null {
  if (rating == null || rating <= 0) return null;
  return rating >= 8 ? '8' : rating >= 7 ? '7' : rating >= 6 ? '6' : 'low';
}

function pictureOf(p: Picture): string[] {
  const l = lines(p);
  const size = l == null ? [] : [l >= 2160 * 0.9 ? '4k' : l >= 1080 * 0.9 ? 'fhd' : l >= 720 * 0.9 ? 'hd' : 'sd'];
  return p.hdr ? [...size, 'hdr'] : size;
}

/** A title's values of each filter: none where nothing is known of it. A film has the pictures of all its versions. */
export function valuesOf<T extends Filterable>(t: T, own?: Own<T>): Filters {
  const score = scoreOf(t.rating);
  const age = t.certification?.trim();
  const mine = own?.(t);
  return {
    decade: t.year ? [String(Math.floor(t.year / 10) * 10)] : [],
    score: score ? [score] : [],
    picture: [...new Set((t.versions?.length ? t.versions : [t]).flatMap(pictureOf))],
    age: age ? [age] : [],
    channel: t.channel?.trim() ? [t.channel.trim()] : [],
    folder: mine?.folder ?? [],
    label: mine?.label ?? [],
    collection: mine?.collection ?? [],
  };
}

const fits = (values: Filters, chosen: Filters, but?: FilterKey) =>
  FILTER_KEYS.every((key) => key === but || chosen[key].length === 0 || chosen[key].some((v) => values[key].includes(v)));

/** Only the titles that have one of the chosen values of every filter in use. */
export function narrow<T extends Filterable>(titles: T[], chosen: Filters, own?: Own<T>): T[] {
  return FILTER_KEYS.every((key) => chosen[key].length === 0) ? titles : titles.filter((t) => fits(valuesOf(t, own), chosen));
}

const numbered = new Intl.Collator(undefined, { numeric: true });

function inOrder(key: FilterKey, values: string[]): string[] {
  if (key === 'decade') return values.sort((a, b) => Number(b) - Number(a));
  if (key === 'score') return SCORES.filter((v) => values.includes(v));
  if (key === 'picture') return PICTURES.filter((v) => values.includes(v));
  if (key === 'label' || key === 'collection' || key === 'channel' || key === 'folder') return values.sort(numbered.compare);
  const known = (v: string) => (AGES.indexOf(v) + 1 || AGES.length + 1);
  return values.sort((a, b) => known(a) - known(b) || numbered.compare(a, b));
}

function labelOf(key: FilterKey, value: string): string {
  if (key === 'decade') return strings.browse.decade(value);
  if (key === 'score') return (strings.browse.scores as Record<string, string>)[value] ?? value;
  if (key === 'picture') return (strings.browse.pictures as Record<string, string>)[value] ?? value;
  return value;
}

/**
 * What each filter offers for these titles: every value any of them has, in its own order, with how many titles it
 * would leave while the other filters stay as they are. A filter with fewer than two values has nothing to choose
 * from and offers none; the person's own labels and collections are offered from the first one, since a title may
 * have none.
 */
export function filterOptions<T extends Filterable>(titles: T[], chosen: Filters, own?: Own<T>): Record<FilterKey, FilterOption[]> {
  const all = titles.map((t) => valuesOf(t, own));
  const out = {} as Record<FilterKey, FilterOption[]>;
  for (const key of FILTER_KEYS) {
    const counts = new Map<string, number>();
    for (const values of all) {
      const counted = fits(values, chosen, key);
      for (const v of values[key]) counts.set(v, (counts.get(v) ?? 0) + (counted ? 1 : 0));
    }
    const options = inOrder(key, [...counts.keys()]).map((value) => ({ value, label: labelOf(key, value), count: counts.get(value) ?? 0 }));
    out[key] = options.length > (key === 'label' || key === 'collection' ? 0 : 1) ? options : [];
  }
  return out;
}

/** Only the chosen values that are still offered: a value whose last title is gone narrows nothing. */
export function offered(chosen: Filters, options: Record<FilterKey, FilterOption[]>): Filters {
  const out = { ...NO_FILTERS };
  for (const key of FILTER_KEYS) out[key] = chosen[key].filter((v) => options[key].some((o) => o.value === v));
  return out;
}

export const anyFilter = (chosen: Filters) => FILTER_KEYS.some((key) => chosen[key].length > 0);

/** How a shelf is narrowed: its category, only what was saved or everything, and its filters. */
export interface ShelfView {
  category: string;
  saved: boolean;
  filters: Filters;
}
export const NO_VIEW: ShelfView = { category: 'all', saved: false, filters: NO_FILTERS };

const wordsOf = (value: unknown): string[] => (Array.isArray(value) ? value.filter((v): v is string => typeof v === 'string') : []);

/**
 * A shelf's view as it was kept on this device, read by this version: whatever is missing, or of another shape (an
 * older version's, or anyone's), is as if it was never chosen. Values that no longer exist are dropped where they
 * are used (`offered`), since they depend on the library.
 */
export function restoreView(value: unknown): ShelfView {
  if (!value || typeof value !== 'object') return NO_VIEW;
  const kept = value as { category?: unknown; saved?: unknown; filters?: unknown };
  const filters = (kept.filters && typeof kept.filters === 'object' ? kept.filters : {}) as Record<string, unknown>;
  const out = { ...NO_FILTERS };
  for (const key of FILTER_KEYS) out[key] = wordsOf(filters[key]);
  return { category: typeof kept.category === 'string' ? kept.category : 'all', saved: kept.saved === true, filters: out };
}
