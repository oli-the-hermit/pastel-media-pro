/** The Logs page's numbers: per operation, how often, how long (median, 95th percentile, longest, all), how many items. */
import type { SpanEntry } from './logStore';

export interface Stat {
  /** `area/name`. */
  key: string;
  area: string;
  name: string;
  count: number;
  median: number;
  p95: number;
  max: number;
  total: number;
  /** Items done in all, and per second of the time it took, where the spans say. */
  items: number | null;
  perSecond: number | null;
}

/** The `p`-th percentile of sorted numbers, nearest rank (p95 of 20 values is the 19th). */
export function percentile(sorted: readonly number[], p: number): number {
  if (!sorted.length) return 0;
  const rank = Math.ceil((p / 100) * sorted.length);
  return sorted[Math.min(sorted.length, Math.max(1, rank)) - 1]!;
}

/** The middle value; the mean of the two middle ones for an even count. */
export function median(sorted: readonly number[]): number {
  if (!sorted.length) return 0;
  const mid = sorted.length >> 1;
  return sorted.length % 2 ? sorted[mid]! : (sorted[mid - 1]! + sorted[mid]!) / 2;
}

const round = (n: number) => Math.round(n * 10) / 10;

export function stats(spans: readonly Pick<SpanEntry, 'area' | 'name' | 'ms' | 'items'>[]): Stat[] {
  const groups = new Map<string, { area: string; name: string; times: number[]; items: number; counted: number; countedMs: number }>();
  for (const s of spans) {
    const key = `${s.area}/${s.name}`;
    let g = groups.get(key);
    if (!g) groups.set(key, (g = { area: s.area, name: s.name, times: [], items: 0, counted: 0, countedMs: 0 }));
    g.times.push(s.ms);
    if (s.items != null) {
      g.items += s.items;
      g.counted++;
      g.countedMs += s.ms;
    }
  }
  return [...groups].map(([key, g]) => {
    const sorted = [...g.times].sort((a, b) => a - b);
    return {
      key,
      area: g.area,
      name: g.name,
      count: sorted.length,
      median: round(median(sorted)),
      p95: round(percentile(sorted, 95)),
      max: round(sorted[sorted.length - 1] ?? 0),
      total: round(sorted.reduce((a, b) => a + b, 0)),
      items: g.counted ? g.items : null,
      perSecond: g.counted && g.countedMs > 0 ? round((g.items / g.countedMs) * 1000) : null,
    };
  });
}

export type SortKey = 'p95' | 'median' | 'max' | 'total' | 'count' | 'name';

/** Slowest first (or most first); by name, A to Z. */
export function sortStats(list: readonly Stat[], by: SortKey): Stat[] {
  return [...list].sort((a, b) => (by === 'name' ? a.key.localeCompare(b.key) : b[by] - a[by] || a.key.localeCompare(b.key)));
}

export interface Compared {
  key: string;
  a: Stat | null;
  b: Stat | null;
  /** How much the second run's median and p95 changed, in per cent of the first's (null when one is missing). */
  medianChange: number | null;
  p95Change: number | null;
}

const change = (from: number | undefined, to: number | undefined) => (from == null || to == null || from === 0 ? null : Math.round(((to - from) / from) * 1000) / 10);

/** Two runs' numbers side by side, by operation; the biggest slow-downs first. */
export function compare(a: readonly Stat[], b: readonly Stat[]): Compared[] {
  const byKey = new Map<string, Compared>();
  for (const s of a) byKey.set(s.key, { key: s.key, a: s, b: null, medianChange: null, p95Change: null });
  for (const s of b) {
    const row = byKey.get(s.key) ?? { key: s.key, a: null, b: null, medianChange: null, p95Change: null };
    row.b = s;
    byKey.set(s.key, row);
  }
  for (const row of byKey.values()) {
    row.medianChange = change(row.a?.median, row.b?.median);
    row.p95Change = change(row.a?.p95, row.b?.p95);
  }
  return [...byKey.values()].sort((x, y) => (y.p95Change ?? -Infinity) - (x.p95Change ?? -Infinity) || x.key.localeCompare(y.key));
}
