import { describe, expect, it } from 'vitest';
import { compare, median, percentile, sortStats, stats } from './logStats';
import { addAppLog, addEntry, areaOf, clearLog, KEPT, logStore, Ring } from './logStore';

describe('the log', () => {
  it('keeps only the newest in its ring', () => {
    const ring = new Ring<number>(3);
    for (let n = 0; n < 10; n++) ring.push(n);
    expect(ring.items()).toEqual([7, 8, 9]);
    ring.push(10, 11, 12, 13);
    expect(ring.items()).toEqual([11, 12, 13]);
  });

  it('never holds more than it keeps', () => {
    clearLog();
    for (let n = 0; n < KEPT + 50; n++) addEntry('info', 'test', `line ${n}`);
    expect(logStore.entries.size).toBe(KEPT);
    expect(logStore.entries.items()[0]!.message).toBe('line 50');
    addAppLog({ entries: [{ id: 7, t: 1, level: 'error', area: 'panic', message: 'boom' }], spans: [{ id: 8, t: 1, area: 'library', name: 'library read', ms: 4, items: 10 }], last: 8 });
    expect(logStore.entries.items().at(-1)).toMatchObject({ id: 'a7', source: 'app', message: 'boom' });
    expect(logStore.spans.items().at(-1)).toMatchObject({ id: 'a8', items: 10 });
    clearLog();
  });

  it('puts commands in their areas', () => {
    expect(areaOf('engine_load')).toBe('player');
    expect(areaOf('library_image')).toBe('pictures');
    expect(areaOf('library_cover')).toBe('pictures');
    expect(areaOf('library_get')).toBe('library');
    expect(areaOf('online_search')).toBe('online');
    expect(areaOf('music_lookup_now')).toBe('online');
    expect(areaOf('perf_report')).toBe('ipc');
  });
});

describe('the numbers', () => {
  it('works out median and percentiles', () => {
    expect(median([1, 2, 3])).toBe(2);
    expect(median([1, 2, 3, 4])).toBe(2.5);
    const twenty = Array.from({ length: 20 }, (_, n) => n + 1);
    expect(percentile(twenty, 95)).toBe(19);
    expect(percentile(twenty, 100)).toBe(20);
    expect(percentile([5], 95)).toBe(5);
    expect(percentile([], 95)).toBe(0);
  });

  it('adds up an operation and sorts slowest first', () => {
    const rows = stats([
      { area: 'library', name: 'import', ms: 1000, items: 100 },
      { area: 'library', name: 'import', ms: 3000, items: 200 },
      { area: 'player', name: 'engine_load', ms: 40 },
      { area: 'player', name: 'engine_load', ms: 60 },
      { area: 'player', name: 'engine_load', ms: 50 },
    ]);
    const imp = rows.find((r) => r.key === 'library/import')!;
    expect(imp).toMatchObject({ count: 2, median: 2000, p95: 3000, max: 3000, total: 4000, items: 300, perSecond: 75 });
    const load = rows.find((r) => r.key === 'player/engine_load')!;
    expect(load).toMatchObject({ count: 3, median: 50, max: 60, total: 150, items: null, perSecond: null });
    expect(sortStats(rows, 'p95').map((r) => r.key)).toEqual(['library/import', 'player/engine_load']);
    expect(sortStats(rows, 'count').map((r) => r.key)).toEqual(['player/engine_load', 'library/import']);
  });

  it('compares two runs', () => {
    const before = stats([{ area: 'a', name: 'x', ms: 100 }, { area: 'a', name: 'gone', ms: 5 }]);
    const after = stats([{ area: 'a', name: 'x', ms: 150 }, { area: 'a', name: 'new', ms: 7 }]);
    const rows = compare(before, after);
    expect(rows[0]).toMatchObject({ key: 'a/x', medianChange: 50, p95Change: 50 });
    expect(rows.find((r) => r.key === 'a/gone')).toMatchObject({ b: null, p95Change: null });
    expect(rows.find((r) => r.key === 'a/new')).toMatchObject({ a: null, p95Change: null });
  });
});
