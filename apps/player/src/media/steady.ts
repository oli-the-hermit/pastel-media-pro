/**
 * What stays the same, kept the same (Plan 8, Round O). The library is read again after every change in the
 * background (a frame made, a title looked up), and almost all of it comes back as it was. A title that did not
 * change keeps the object it had, so a tile that shows it is not drawn again: a grid of 1,500 redraws the one
 * that changed.
 */
import { useCallback, useRef } from 'react';

const hasId = (item: unknown): item is { id: string | number } =>
  typeof item === 'object' && item !== null && (typeof (item as { id?: unknown }).id === 'string' || typeof (item as { id?: unknown }).id === 'number');

/**
 * `after`, with every part that equals its part of `before` taken from `before`. Things in a list are matched by
 * their `id` when all of them have one (a list read again may be in another order), otherwise by their place.
 * The whole of `before` comes back when nothing changed.
 */
export function keepSame<T>(before: T, after: T): T {
  return keep(before, after) as T;
}

function keep(before: unknown, after: unknown): unknown {
  if (Object.is(before, after)) return before;
  if (typeof before !== 'object' || typeof after !== 'object' || before === null || after === null) return after;
  if (Array.isArray(after)) {
    if (!Array.isArray(before)) return after;
    const known = before.every(hasId) && after.every(hasId) ? new Map(before.map((item) => [(item as { id: string | number }).id, item])) : null;
    let same = before.length === after.length;
    const out = after.map((item, i) => {
      const old: unknown = known ? known.get((item as { id: string | number }).id) : before[i];
      const kept = old === undefined ? item : keep(old, item);
      if (kept !== before[i]) same = false;
      return kept;
    });
    return same ? before : out;
  }
  if (Array.isArray(before)) return after;
  const was = before as Record<string, unknown>;
  const now = after as Record<string, unknown>;
  const keys = Object.keys(now);
  let same = keys.length === Object.keys(was).length;
  const out: Record<string, unknown> = {};
  for (const key of keys) {
    const kept = key in was ? keep(was[key], now[key]) : now[key];
    out[key] = kept;
    if (!(key in was) || kept !== was[key]) same = false;
  }
  return same ? before : out;
}

/** The same things in the same order. */
export function sameItems<T>(a: readonly T[], b: readonly T[]): boolean {
  return a === b || (a.length === b.length && a.every((item, i) => item === b[i]));
}

/**
 * A function that never changes and calls the newest `fn`: what a tile that is drawn again only for its own
 * title is given to call, so a new closure in the page around it is no reason to draw it.
 */
export function useLatest<A extends unknown[], R>(fn: (...args: A) => R): (...args: A) => R {
  const latest = useRef(fn);
  latest.current = fn;
  return useCallback((...args: A) => latest.current(...args), []);
}
