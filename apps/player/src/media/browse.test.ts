import { describe, expect, it } from 'vitest';
import { strings } from '../strings';
import { NO_FILTERS, NO_VIEW, anyFilter, filterOptions, folderOf, narrow, offered, restoreView, valuesOf, type Filterable, type Filters } from './browse';

const film = (name: string, more: Filterable): Filterable & { name: string } => ({ name, ...more });
const FILMS = [
  film('Heat', { year: 1995, rating: 8.3, certification: 'R', width: 1920, height: 800 }),
  film('Ronin', { year: 1998, rating: 7.2, certification: 'R', width: 3840, height: 2160, hdr: 'HDR10' }),
  film('Up', { year: 2009, rating: 8.2, certification: 'PG', width: 1280, height: 720 }),
  film('Solaris', { year: 1972, rating: 7.9, width: 720, height: 480 }),
  film('Home video', {}),
  // Two versions: it has both pictures
  film('Alien', { year: 1979, rating: 8.5, certification: 'R', width: 3840, height: 1600, versions: [{ width: 3840, height: 1600, hdr: 'HDR10' }, { width: 1920, height: 800 }] }),
];
const names = (titles: { name: string }[]) => titles.map((t) => t.name);
const only = (some: Partial<Filters>): Filters => ({ ...NO_FILTERS, ...some });

describe('A shelf\'s view, kept between visits', () => {
  it('is read back as it was kept', () => {
    const view = { category: 'crime', saved: true, filters: only({ decade: ['1990'], age: ['R', 'PG'] }) };
    expect(restoreView(JSON.parse(JSON.stringify(view)))).toEqual(view);
  });

  it('takes what is missing or of another shape as never chosen', () => {
    expect(restoreView(null)).toEqual(NO_VIEW);
    expect(restoreView('all')).toEqual(NO_VIEW);
    expect(restoreView({})).toEqual(NO_VIEW);
    // An older version's: a filter it did not have yet, one this version no longer has, values that are not words
    expect(restoreView({ category: 7, saved: 'yes', filters: { decade: ['1990', 5, null], studio: ['A24'], score: '8' } })).toEqual({
      category: 'all',
      saved: false,
      filters: only({ decade: ['1990'] }),
    });
  });
});

describe('The filters of a shelf', () => {
  it('reads what a title has of each', () => {
    expect(valuesOf(FILMS[0])).toEqual(only({ decade: ['1990'], score: ['8'], picture: ['fhd'], age: ['R'] }));
    expect(valuesOf(FILMS[1])).toEqual(only({ decade: ['1990'], score: ['7'], picture: ['4k', 'hdr'], age: ['R'] }));
    expect(valuesOf(FILMS[3])).toEqual(only({ decade: ['1970'], score: ['7'], picture: ['sd'] }));
    expect(valuesOf(FILMS[4])).toEqual(NO_FILTERS);
    expect(valuesOf(FILMS[5]).picture).toEqual(['4k', 'hdr', 'fhd']);
    expect(valuesOf({ rating: 5.9 }).score).toEqual(['low']);
    expect(valuesOf({ rating: 0, certification: '  ' })).toEqual(NO_FILTERS);
  });

  it('keeps the titles with one of the chosen values of every filter in use', () => {
    expect(narrow(FILMS, NO_FILTERS)).toBe(FILMS);
    expect(names(narrow(FILMS, only({ decade: ['1990'] })))).toEqual(['Heat', 'Ronin']);
    // Several values of one filter: either
    expect(names(narrow(FILMS, only({ decade: ['1990', '1970'] })))).toEqual(['Heat', 'Ronin', 'Solaris', 'Alien']);
    // Several filters: all of them
    expect(names(narrow(FILMS, only({ decade: ['1990', '1970'], score: ['8'] })))).toEqual(['Heat', 'Alien']);
    expect(names(narrow(FILMS, only({ picture: ['hdr'] })))).toEqual(['Ronin', 'Alien']);
    expect(names(narrow(FILMS, only({ picture: ['fhd'], age: ['R'] })))).toEqual(['Heat', 'Alien']);
    // A title of which nothing is known has no value to be kept by
    expect(names(narrow(FILMS, only({ age: ['PG'] })))).toEqual(['Up']);
  });

  it('offers every value the titles have, in its own order, with what it would leave', () => {
    const options = filterOptions(FILMS, NO_FILTERS);
    expect(options.decade).toEqual([
      { value: '2000', label: strings.browse.decade('2000'), count: 1 },
      { value: '1990', label: strings.browse.decade('1990'), count: 2 },
      { value: '1970', label: strings.browse.decade('1970'), count: 2 },
    ]);
    expect(options.score.map((o) => [o.value, o.count])).toEqual([['8', 3], ['7', 2]]);
    expect(options.picture.map((o) => [o.label, o.count])).toEqual([['Ultra HD', 2], ['Full HD', 2], ['HD', 1], ['SD', 1], ['High dynamic range', 2]]);
    expect(options.age.map((o) => [o.value, o.count])).toEqual([['PG', 1], ['R', 3]]);
    // With a decade chosen the others count within it; the decade's own counts stay what choosing each would give
    const nineties = filterOptions(FILMS, only({ decade: ['1990'] }));
    expect(nineties.score.map((o) => [o.value, o.count])).toEqual([['8', 1], ['7', 1]]);
    expect(nineties.decade.map((o) => o.count)).toEqual([1, 2, 2]);
    expect(nineties.age.map((o) => [o.value, o.count])).toEqual([['PG', 0], ['R', 2]]);
  });

  it('offers nothing of a filter with less than two values, and sorts another country’s age ratings by number', () => {
    const series = [{ year: 2017, rating: 8.7, certification: '16' }, { year: 2019, rating: 8.1, certification: '6' }, { year: 2015, certification: '12' }];
    const options = filterOptions(series, NO_FILTERS);
    expect([options.decade, options.score, options.picture]).toEqual([[], [], []]);
    expect(options.age.map((o) => o.value)).toEqual(['6', '12', '16']);
  });

  it('narrows by the person’s own labels and collections, which are kept apart from the library', () => {
    // As organise.ts says them: by name
    const own = (t: { name: string }) => ({
      label: { Heat: ['noir', 'To rewatch'], Ronin: ['noir'] }[t.name] ?? [],
      collection: { Heat: ['Rainy day'] }[t.name] ?? [],
    });
    expect(valuesOf(FILMS[0], own)).toEqual(only({ decade: ['1990'], score: ['8'], picture: ['fhd'], age: ['R'], label: ['noir', 'To rewatch'], collection: ['Rainy day'] }));
    expect(names(narrow(FILMS, only({ label: ['noir'] }), own))).toEqual(['Heat', 'Ronin']);
    // Several labels: any of them; with another filter: both
    expect(names(narrow(FILMS, only({ label: ['To rewatch', 'nothing'] }), own))).toEqual(['Heat']);
    expect(names(narrow(FILMS, only({ label: ['noir'], picture: ['4k'] }), own))).toEqual(['Ronin']);
    expect(names(narrow(FILMS, only({ collection: ['Rainy day'] }), own))).toEqual(['Heat']);
    // Without them a title has none
    expect(names(narrow(FILMS, only({ label: ['noir'] })))).toEqual([]);

    const options = filterOptions(FILMS, NO_FILTERS, own);
    expect(options.label).toEqual([{ value: 'noir', label: 'noir', count: 2 }, { value: 'To rewatch', label: 'To rewatch', count: 1 }]);
    // One is enough to offer: most titles have none
    expect(options.collection).toEqual([{ value: 'Rainy day', label: 'Rainy day', count: 1 }]);
    expect(filterOptions(FILMS, NO_FILTERS).label).toEqual([]);
  });

  it('narrows by the folder a file is in, where the shelf says it: a film is in a folder of its own', () => {
    expect([folderOf('D:\\Videos\\Phone\\a.mp4'), folderOf('/home/me/Phone/a.mp4'), folderOf('a.mp4')]).toEqual(['Phone', 'Phone', '']);
    const clips = [film('A', {}), film('B', {}), film('C', {})];
    const where: Record<string, string> = { A: 'Phone', B: 'Phone', C: 'Trip 2' };
    const own = (t: { name: string }) => ({ label: [], collection: [], folder: [where[t.name]] });
    expect(filterOptions(clips, NO_FILTERS, own).folder).toEqual([{ value: 'Phone', label: 'Phone', count: 2 }, { value: 'Trip 2', label: 'Trip 2', count: 1 }]);
    expect(names(narrow(clips, only({ folder: ['Trip 2'] }), own))).toEqual(['C']);
    // Not said: nothing to choose from
    expect(filterOptions(clips, NO_FILTERS).folder).toEqual([]);
    expect(restoreView({ category: 'all', saved: false, filters: { folder: ['Phone'] } }).filters.folder).toEqual(['Phone']);
  });

  it('narrows downloaded videos by who put them online, once there are two channels to choose from', () => {
    const clips = [film('Talk', { channel: 'Slow Talks' }), film('Walk', { channel: ' Slow Walks ' }), film('Talk 2', { channel: 'Slow Talks' }), film('Holiday', {}), film('Blank', { channel: '  ' })];
    expect(valuesOf(clips[1]).channel).toEqual(['Slow Walks']);
    expect([valuesOf(clips[3]).channel, valuesOf(clips[4]).channel]).toEqual([[], []]);
    expect(filterOptions(clips, NO_FILTERS).channel).toEqual([{ value: 'Slow Talks', label: 'Slow Talks', count: 2 }, { value: 'Slow Walks', label: 'Slow Walks', count: 1 }]);
    expect(names(narrow(clips, only({ channel: ['Slow Talks'] })))).toEqual(['Talk', 'Talk 2']);
    expect(names(narrow(clips, only({ channel: ['Slow Talks', 'Slow Walks'] })))).toEqual(['Talk', 'Walk', 'Talk 2']);
    // One channel alone is nothing to choose from; a kept view with one is read back
    expect(filterOptions(clips.slice(0, 1), NO_FILTERS).channel).toEqual([]);
    expect(restoreView({ category: 'web', saved: false, filters: { channel: ['Slow Talks'] } })).toEqual({ category: 'web', saved: false, filters: only({ channel: ['Slow Talks'] }) });
  });

  it('lets go of a chosen value that is no longer offered', () => {
    const options = filterOptions(FILMS, NO_FILTERS);
    const chosen = only({ decade: ['1990', '1920'], age: ['X'] });
    expect(offered(chosen, options)).toEqual(only({ decade: ['1990'] }));
    expect([anyFilter(chosen), anyFilter(NO_FILTERS), anyFilter(offered(only({ age: ['X'] }), options))]).toEqual([true, false, false]);
  });
});
