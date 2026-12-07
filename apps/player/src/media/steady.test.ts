import { renderHook } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { keepSame, sameItems, useLatest } from './steady';

const film = (id: string, over: Record<string, unknown> = {}) => ({ id, title: `Film ${id}`, year: 1999, genres: ['Drama'], poster: null as string | null, ...over });

describe('keepSame', () => {
  it('gives back what was there when nothing changed', () => {
    const before = { roots: ['D:/films'], movies: [film('a'), film('b')], scanMs: 4 };
    const after = JSON.parse(JSON.stringify(before)) as typeof before;
    expect(keepSame(before, after)).toBe(before);
  });

  it('keeps every title that did not change, and takes the one that did', () => {
    const before = { movies: [film('a'), film('b'), film('c')], scanMs: 4 };
    const after = { movies: [film('a'), film('b', { poster: 'abc' }), film('c')], scanMs: 9 };
    const kept = keepSame(before, after);
    expect(kept).not.toBe(before);
    expect(kept.scanMs).toBe(9);
    expect(kept.movies).not.toBe(before.movies);
    expect(kept.movies[0]).toBe(before.movies[0]);
    expect(kept.movies[2]).toBe(before.movies[2]);
    expect(kept.movies[1]).not.toBe(before.movies[1]);
    expect(kept.movies[1]).toEqual(after.movies[1]);
    // What a changed title still shares with its old self is kept too.
    expect(kept.movies[1].genres).toBe(before.movies[1].genres);
  });

  it('finds a title by its id when the list comes in another order, or grows', () => {
    const before = [film('a'), film('b')];
    const after = [film('new'), film('b'), film('a')];
    const kept = keepSame(before, after);
    expect(kept.map((f) => f.id)).toEqual(['new', 'b', 'a']);
    expect(kept[1]).toBe(before[1]);
    expect(kept[2]).toBe(before[0]);
    expect(keepSame(before, [film('a')])).not.toBe(before);
  });

  it('goes by place where things have no id, and tells null, lists and things apart', () => {
    const before = { parts: [{ path: 'a.mkv' }, { path: 'b.mkv' }], said: null as { title: string } | null, n: [1, 2] as number[] | null };
    const after = { parts: [{ path: 'a.mkv' }, { path: 'c.mkv' }], said: { title: 'Heat' }, n: null };
    const kept = keepSame(before, after);
    expect(kept.parts[0]).toBe(before.parts[0]);
    expect(kept.parts[1]).toEqual({ path: 'c.mkv' });
    expect(kept.said).toEqual({ title: 'Heat' });
    expect(kept.n).toBeNull();
    expect(keepSame<unknown>({ a: 1 }, { a: 1, b: 2 })).toEqual({ a: 1, b: 2 });
    expect(keepSame<unknown>({ a: 1, b: 2 }, { a: 1 })).toEqual({ a: 1 });
    expect(keepSame<unknown>([1], { 0: 1 })).toEqual({ 0: 1 });
  });
});

describe('sameItems', () => {
  it('is the same things in the same order', () => {
    const [a, b] = [film('a'), film('b')];
    expect(sameItems([a, b], [a, b])).toBe(true);
    expect(sameItems([a, b], [b, a])).toBe(false);
    expect(sameItems([a], [a, b])).toBe(false);
    expect(sameItems([a], [film('a')])).toBe(false);
  });
});

describe('useLatest', () => {
  it('stays the same function and calls the newest one', () => {
    const first = vi.fn(() => 1);
    const second = vi.fn(() => 2);
    const { result, rerender } = renderHook(({ fn }) => useLatest(fn), { initialProps: { fn: first } });
    const kept = result.current;
    expect(kept()).toBe(1);
    rerender({ fn: second });
    expect(result.current).toBe(kept);
    expect(kept()).toBe(2);
    expect(first).toHaveBeenCalledTimes(1);
  });
});
