import { beforeEach, describe, expect, it } from 'vitest';
import type { LibSeries, LibVersion, LibVideo } from './library';
import {
  collectionsOf, countsOf, createCollection, createLabel, deleteCollection, deleteLabel, hasLabel, inCollection, labelsOf, loadOrganise, recentOf, renameLabel, resetOrganise, setInCollection,
  setLabel, stateAcross, tidyName, titlesWith, updateCollection, type OrgTitle,
} from './organise';

const video = (id: string, title: string, more: Partial<LibVideo> = {}): LibVideo => ({
  id, title, year: null, season: null, episode: null, episodeTitle: null, fileName: `${title}.mkv`, path: `D:/Videos/${title}.mkv`, ...more,
});
const heat = video('v1', 'Heat');
const ronin = video('v2', 'Ronin');
const dark: LibSeries = { id: 's0', key: 'dark', title: 'Dark', episodes: [video('v10', 'Dark', { season: 1, episode: 1 })] };
const [h, r, d]: OrgTitle[] = [{ video: heat }, { video: ronin }, { series: dark }];
const shelves = { films: [heat, ronin], clips: [], verticals: [], series: [dark] };

/** What is kept now, as the pages read it. */
async function org() {
  const { useOrganise } = await import('./organise');
  const { renderHook } = await import('@testing-library/react');
  return renderHook(() => useOrganise()).result.current;
}

beforeEach(() => {
  window.localStorage.clear();
  resetOrganise();
});

describe('A person’s labels', () => {
  it('are given to several titles at once, and matched without their letters’ case', async () => {
    await setLabel([h, d], '  Film   noir ', true);
    await setLabel([r], 'FILM NOIR', true);
    const o = await org();
    expect(o.labels.map((l) => l.name)).toEqual(['Film noir']);
    expect([labelsOf(o, h), labelsOf(o, r), labelsOf(o, d)]).toEqual([['Film noir'], ['Film noir'], ['Film noir']]);
    expect(hasLabel(o, h, 'film NOIR')).toBe(true);
    // Given again, a title has it once
    await setLabel([h], 'film noir', true);
    expect((await org()).tags).toHaveLength(3);

    await setLabel([h], 'Film Noir', false);
    await createLabel('To rewatch');
    const after = await org();
    expect([labelsOf(after, h), labelsOf(after, r)]).toEqual([[], ['Film noir']]);
    expect(after.labels.map((l) => l.name)).toEqual(['Film noir', 'To rewatch']);
    expect(tidyName('  a   b ')).toBe('a b');
  });

  it('follow a film whichever of its files is the one that names it', async () => {
    await setLabel([h], 'noir', true);
    // Another of its files is the best one now: the film's id is that file's
    const better = video('v9', 'Heat', { versions: [{ id: 'v9', path: 'a', fileName: 'a' }, { id: 'v1', path: 'b', fileName: 'b' }] as LibVersion[] });
    const o = await org();
    expect(labelsOf(o, { video: better })).toEqual(['noir']);
    // Taken from it by whichever file has it
    await setLabel([{ video: better }], 'noir', false);
    expect((await org()).tags).toEqual([]);
  });

  it('say whether all, some or none of a selection have one', async () => {
    await setLabel([h, r], 'noir', true);
    await setLabel([h], 'kids', true);
    const o = await org();
    const all = [h, r, d];
    expect(stateAcross(all, (t) => hasLabel(o, t, 'noir'))).toBe('mixed');
    expect(stateAcross([h, r], (t) => hasLabel(o, t, 'noir'))).toBe(true);
    expect(stateAcross(all, (t) => hasLabel(o, t, 'nothing'))).toBe(false);
  });

  it('are renamed on every title, never to a name another has, and go from their titles when deleted', async () => {
    await setLabel([h, d], 'noir', true);
    await setLabel([h], 'Kids', true);
    await renameLabel('NOIR', 'Film noir');
    expect(labelsOf(await org(), h)).toEqual(['Film noir', 'Kids']);
    await expect(renameLabel('Film noir', 'kids')).rejects.toThrow('taken');
    await renameLabel('film noir', 'FILM NOIR');
    expect(labelsOf(await org(), d)).toEqual(['FILM NOIR']);
    await deleteLabel('film noir');
    const o = await org();
    expect([o.labels.map((l) => l.name), labelsOf(o, h), labelsOf(o, d)]).toEqual([['Kids'], ['Kids'], []]);
  });
});

describe('A person’s collections', () => {
  it('hold titles, can be pinned and renamed, and let go of their titles when deleted', async () => {
    const rainy = await createCollection(' Rainy  day ');
    expect(rainy.name).toBe('Rainy day');
    await expect(createCollection('rainy DAY')).rejects.toThrow('taken');
    const sunday = await createCollection('Sunday');
    await setInCollection([h, d], rainy.id, true);
    await setInCollection([h], sunday.id, true);
    await setInCollection([h], rainy.id, true);
    let o = await org();
    expect(collectionsOf(o, h).map((c) => c.name)).toEqual(['Rainy day', 'Sunday']);
    expect([inCollection(o, d, rainy.id), inCollection(o, r, rainy.id)]).toEqual([true, false]);
    expect(o.members).toHaveLength(3);

    await setInCollection([d], rainy.id, false);
    await updateCollection(rainy.id, { pinned: true });
    await updateCollection(rainy.id, { name: 'Rainy days' });
    await expect(updateCollection(rainy.id, { name: 'sunday' })).rejects.toThrow('taken');
    o = await org();
    expect(o.collections.map((c) => [c.name, c.pinned])).toEqual([['Rainy days', true], ['Sunday', false]]);
    expect(collectionsOf(o, d)).toEqual([]);

    await deleteCollection(rainy.id);
    o = await org();
    expect(collectionsOf(o, h).map((c) => c.name)).toEqual(['Sunday']);
  });

  it('list the library’s titles that are in one, count them, and say which were used last', async () => {
    const rainy = await createCollection('Rainy day');
    await setInCollection([h, d], rainy.id, true);
    await setLabel([r, d], 'noir', true);
    const o = await org();
    expect(titlesWith(o, shelves, { collection: rainy.id })).toEqual({ films: [heat], clips: [], verticals: [], series: [dark] });
    expect(titlesWith(o, shelves, { label: 'NOIR' })).toEqual({ films: [ronin], clips: [], verticals: [], series: [dark] });
    const counts = countsOf(o, shelves);
    expect([counts.labels.get('noir'), counts.collections.get(rainy.id)]).toEqual([2, 2]);
    expect(recentOf([{ usedAt: 1, n: 'a' }, { usedAt: 9, n: 'b' }, { usedAt: 5, n: 'c' }], 2).map((x) => x.n)).toEqual(['b', 'c']);
  });

  it('are kept on the device in the web version, and read again', async () => {
    const rainy = await createCollection('Rainy day');
    await setInCollection([h], rainy.id, true);
    await setLabel([h], 'noir', true);
    resetOrganise();
    await loadOrganise();
    const o = await org();
    expect([labelsOf(o, h), collectionsOf(o, h).map((c) => c.name)]).toEqual([['noir'], ['Rainy day']]);
  });
});
