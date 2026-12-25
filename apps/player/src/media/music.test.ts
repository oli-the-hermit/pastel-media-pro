import { describe, expect, it } from 'vitest';
import type { Play } from './history';
import type { LibAlbum, LibTrack } from './library';
import { NO_ALBUM, albumStillOpen, artistId, buildMusic, fold, searchMusic, sortAlbums, sortArtists, sortSongs, suggestMusic, tooLittle, withOtherNames } from './music';

let n = 0;
const song = (title: string, artist: string, album: string, addedAt = 0): LibTrack => ({
  id: `t${n++}`,
  title,
  artist,
  album,
  number: null,
  disc: null,
  year: null,
  duration: 200,
  path: `D:/Music/${artist}/${album}/${title}.mp3`,
  unplayable: false,
  addedAt,
});
const album = (id: string, title: string, artist: string, tracks: LibTrack[]): LibAlbum => ({ id, title, artist, year: null, trackIds: tracks.map((t) => t.id) });

const lights = song('Northern Lights', 'Aurora Collective', 'Polar Nights', 10);
const melt = song('Meltwater', 'Aurora Collective', 'Polar Nights', 10);
const tide = song('Low Tide', 'Marta Vey', 'Low Tide', 30);
const boats = song('Paper Boats', 'The Quiet Hours', 'Paper Boats', 20);
const demo = song('Demo 3', 'Marta Vey', '', 40);
const stray = song('Untitled', '', '', 5);
const library = {
  tracks: [lights, melt, tide, boats, demo, stray],
  albums: [
    album('a0', 'Polar Nights', 'Aurora Collective', [lights, melt]),
    album('a1', 'Low Tide', 'Marta Vey', [tide]),
    album('a2', 'Paper Boats', 'The Quiet Hours', [boats]),
    // The library makes one nameless album per artist: the page shows them as one entry
    album('a3', '', 'Marta Vey', [demo]),
    album('a4', '', '', [stray]),
  ],
};
const index = buildMusic(library);
const played = (path: string, at: number): [string, Play] => [path, { path, position: 0, duration: 200, finished: true, count: 1, lastPlayedAt: at }];
const names = (xs: { title?: string; name?: string }[]) => xs.map((x) => x.title ?? x.name);

describe('Music, as its page lists it', () => {
  it('gathers the songs without an album into one entry', () => {
    expect(index.albums.map((a) => a.id)).toEqual(['a0', 'a1', 'a2', NO_ALBUM]);
    const loose = index.albums.at(-1)!;
    expect(loose.tracks).toEqual([demo, stray]);
    expect(index.albumOf.get(demo.id)).toBe(loose);
    expect(index.albumOf.get(lights.id)?.title).toBe('Polar Nights');
  });

  it('lists artists by their albums, and by their songs that have no album', () => {
    const marta = index.artists.find((a) => a.name === 'Marta Vey')!;
    expect(marta.albums.map((a) => a.title)).toEqual(['Low Tide']);
    expect(marta.loose).toEqual([demo]);
    expect(marta.songs).toBe(2);
    expect(index.artists.find((a) => a.name === '')?.songs).toBe(1);
    expect(index.artists.find((a) => a.name === 'Aurora Collective')?.songs).toBe(2);
  });

  it('lists a song that is in the library twice once, and knows its other copies', () => {
    const flac: LibTrack = { ...song('Carey', 'Joni Mitchell', 'Blue'), copies: 1, lossless: true };
    const mp3: LibTrack = { ...song('Carey', 'Joni Mitchell', 'Blue'), copyOf: flac.id };
    const twice = buildMusic({ tracks: [flac, mp3], albums: [album('b', 'Blue', 'Joni Mitchell', [flac])] });
    expect(twice.songs).toEqual([flac]);
    expect(twice.albums[0].tracks).toEqual([flac]);
    expect(twice.copiesOf.get(flac.id)).toEqual([mp3]);
  });

  it('keeps an album too little of which is here out of Albums, its songs among the artist’s other songs', () => {
    const help = song('Help Me', 'Joni Mitchell', 'Court and Spark');
    const want = song('All I Want', 'Joni Mitchell', 'Blue');
    const carey = song('Carey', 'Joni Mitchell', 'Blue');
    const lib = { tracks: [help, want, carey], albums: [{ ...album('c', 'Court and Spark', 'Joni Mitchell', [help]), total: 11 }, { ...album('b', 'Blue', 'Joni Mitchell', [want, carey]), total: 4 }] };
    const half = buildMusic(lib, 50);
    expect(half.albums.map((x) => [x.title, x.partial])).toEqual([['Court and Spark', true], ['Blue', false]]);
    // Albums leaves it out; a search still finds it, and its songs are all in Songs
    expect(names(searchMusic(half, '').albums)).toEqual(['Blue']);
    expect(names(searchMusic(half, 'court').albums)).toEqual(['Court and Spark']);
    expect(half.songs).toHaveLength(3);
    const joni = half.artists[0];
    expect([names(joni.albums), joni.loose, joni.songs]).toEqual([['Blue'], [help], 3]);
    // "Every album", "Complete albums only", and an album whose size is not known
    expect(buildMusic(lib, 0).albums.every((x) => !x.partial)).toBe(true);
    expect(buildMusic(lib).albums.every((x) => !x.partial)).toBe(true);
    expect(buildMusic(lib, 100).albums.map((x) => x.partial)).toEqual([true, true]);
    expect([tooLittle(2, null, 100), tooLittle(2, 4, 50), tooLittle(1, 4, 50), tooLittle(5, 4, 100)]).toEqual([false, false, true, false]);
  });

  it('keeps a page open on an album that became one with another, and knows an artist by a new name', () => {
    expect(albumStillOpen(index, { id: 'gone', song: melt.id })?.title).toBe('Polar Nights');
    expect(albumStillOpen(index, { id: 'gone', song: demo.id })?.title).not.toBe('Polar Nights');
    expect(albumStillOpen(index, { id: 'gone' })).toBeUndefined();
    expect(index.artists.find((a) => a.id === artistId('  MARTA vey'))?.name).toBe('Marta Vey');
  });

  it('tells apart two albums of one artist whose names begin the same, and no others', () => {
    const by = 'Les Joyaux De La Princesse';
    const named = (list: [string, string, number?][]) => {
      const songs = list.map(([title, artist], i) => song(`Song ${i}`, artist, title));
      return buildMusic({ tracks: songs, albums: list.map(([title, artist, year], i) => ({ ...album(`b${i}`, title, artist, [songs[i]]), year: year ?? null })) }).albums.map((x) => x.apart);
    };
    expect(named([[`Aux Volontaires Croix de Sang (10'' + Flexi)`, by], ['Aux volontaires croix de sang [CD Edition]', by], ['Exposition Internationale', by]])).toEqual([`10'' + Flexi`, 'CD Edition', undefined]);
    // Inches written apart from their number stay with it
    expect(named([[`Croix De Bois - Croix De Feu (10'')`, by, 2000], [`Croix De Bois - Croix De Feu (10 '') + Flexi`, by, 2000]])).toEqual([undefined, `10 '' + Flexi`]);
    // A number alone takes the word before it; a name that is the start of another has nothing left but its year
    expect(named([['The Complete Recordings Vol. 1', by], ['The Complete Recordings Vol. 2', by]])).toEqual(['Vol. 1', 'Vol. 2']);
    expect(named([['Exposition Internationale', by, 1993], ['Exposition Internationale (Deluxe)', by, 2005]])).toEqual(['1993', 'Deluxe']);
    // Exactly one name: the years, when they are not the same
    expect(named([['Croix de Bois Croix de Feu', by, 1991], ['Croix de bois, croix de feu', by, 1999]])).toEqual(['1991', '1999']);
    expect(named([['Croix de Bois Croix de Feu', by], ['Croix de Bois Croix de Feu', by]])).toEqual([undefined, undefined]);
    // Short names, and other artists, stay as they are
    expect(named([['Blue One', by], ['Blue Two', by], ['The Complete Recordings One', 'A'], ['The Complete Recordings Two', 'B']])).toEqual([undefined, undefined, undefined, undefined]);
  });

  it('lists a compilation under each artist with a song on it', () => {
    const a = song('First', 'Cecil Sharp Project', 'English Folk');
    const b = song('Second', 'Bella Hardy', 'English Folk');
    const folk = buildMusic({ tracks: [a, b], albums: [album('c0', 'English Folk', '', [a, b])] });
    expect(folk.albums[0].various).toBe(true);
    expect(folk.artists.map((x) => [x.name, x.albums.length, x.songs])).toEqual([['Cecil Sharp Project', 1, 1], ['Bella Hardy', 1, 1]]);
    expect(names(searchMusic(folk, 'bella').albums)).toEqual(['English Folk']);
  });

  it('lists what artists made together under each of them, and leaves a band’s own name whole', () => {
    const made = (artist: string, i: number) => {
      const s = song(`Song ${i}`, artist, `Album ${i}`);
      return { s, a: album(`j${i}`, `Album ${i}`, artist, [s]) };
    };
    const all = ['Les Joyaux', 'Blood Axis & Les Joyaux', 'Blood Axis & In Gowan Ring', 'Simon & Garfunkel', 'Ann Lee/Bo Day', 'Bo Day/Ann Lee'].map(made);
    const joint = buildMusic({ tracks: all.map((x) => x.s), albums: all.map((x) => x.a) });
    const of = (name: string) => names(joint.artists.find((a) => a.name === name)?.albums ?? []);
    // By itself elsewhere, or with two different partners
    expect(of('Les Joyaux')).toEqual(['Album 0', 'Album 1']);
    expect(of('Blood Axis')).toEqual(['Album 1', 'Album 2']);
    expect(joint.artists.find((a) => a.name === 'Blood Axis')?.shared).toBe(true);
    // The joint name stays, and nothing is made up from a name seen once, or twice with the same people
    expect(joint.artists).toHaveLength(all.length + 1);
  });

  it('sorts by name as people file it, the nameless last', () => {
    expect(names(sortAlbums(index.albums, 'az', new Map()))).toEqual(['Low Tide', 'Paper Boats', 'Polar Nights', '']);
    expect(names(sortArtists(index.artists, 'az', new Map()))).toEqual(['Aurora Collective', 'Marta Vey', 'The Quiet Hours', '']);
    expect(names(sortArtists(index.artists, 'za', new Map())).slice(0, 2)).toEqual(['', 'The Quiet Hours']);
  });

  it('sorts by what was added last, and by what was played last with the never-played after', () => {
    expect(names(sortAlbums(index.albums, 'added', new Map()))).toEqual(['', 'Low Tide', 'Paper Boats', 'Polar Nights']);
    const history = new Map([played(boats.path, 500), played(melt.path, 900)]);
    expect(names(sortAlbums(index.albums, 'played', history))).toEqual(['Polar Nights', 'Paper Boats', 'Low Tide', '']);
    expect(names(sortSongs(index.songs, 'played', history)).slice(0, 3)).toEqual(['Meltwater', 'Paper Boats', 'Demo 3']);
    expect(names(sortArtists(index.artists, 'played', history))[0]).toBe('Aurora Collective');
  });

  it('finds words by their start, without accents or punctuation', () => {
    expect(fold('Pokémon: The First Movie')).toBe('pokemon the first movie');
    expect(names(searchMusic(index, 'pol ni').albums)).toEqual(['Polar Nights']);
    expect(names(searchMusic(index, 'marta').songs)).toEqual(['Low Tide', 'Demo 3']);
    expect(names(searchMusic(index, 'QUIET').artists)).toEqual(['The Quiet Hours']);
    expect(searchMusic(index, 'ghts').songs).toEqual([]); // the middle of a word doesn't count
    expect(searchMusic(index, '  ').songs).toHaveLength(6);
  });

  it('finds what comes closest when nothing is spelled as it was typed, the closest first', () => {
    // An artist by another name of theirs; the suggestion says which one it was, and only then
    const known = withOtherNames(index, { 'Marta Vey': ['Marta Vey', 'Marta Weiss'] });
    expect(names(searchMusic(known, 'weiss').artists)).toEqual(['Marta Vey']);
    expect(suggestMusic(known, 'weiss').find((s) => s.kind === 'artist')?.other).toBe('Marta Weiss');
    expect(suggestMusic(known, 'marta').find((s) => s.kind === 'artist')?.other).toBeUndefined();
    const near = searchMusic(index, 'Polar Nihgts');
    expect([near.close, names(near.albums)]).toEqual([true, ['Polar Nights']]);
    // A word that is nowhere, among two that are; a word still being typed, with a typo in it
    expect(names(searchMusic(index, 'polar nights deluxe').albums)).toEqual(['Polar Nights']);
    expect(names(searchMusic(index, 'aurroa').artists)).toEqual(['Aurora Collective']);
    expect(suggestMusic(index, 'polar nihgts')[0]).toMatchObject({ kind: 'album', label: 'Polar Nights' });
    // The artist, before what they made with another
    const [own, joint] = [song('Un', 'Les Joyaux', 'Un'), song('Deux', 'Blood Axis & Les Joyaux', 'Deux')];
    const both = buildMusic({ tracks: [joint, own], albums: [album('d', 'Deux', 'Blood Axis & Les Joyaux', [joint]), album('u', 'Un', 'Les Joyaux', [own])] });
    expect(names(searchMusic(both, 'les joyeaux').artists)[0]).toBe('Les Joyaux');
    // Too little of it, or nothing alike; and an exact find is never mixed with close ones
    expect(searchMusic(index, 'marta zzzzzz')).toMatchObject({ songs: [], albums: [], artists: [] });
    expect(searchMusic(index, 'xylophone').artists).toEqual([]);
    expect(searchMusic(index, 'polar').close).toBe(false);
  });

  it('suggests a few of each kind, what starts with the text first', () => {
    const s = suggestMusic(index, 'lo');
    expect(s.map((x) => `${x.kind}:${x.label}`)).toEqual(['album:Low Tide', 'song:Low Tide']);
    expect(suggestMusic(index, 'a').map((x) => x.kind)).toContain('artist');
    expect(suggestMusic(index, '')).toEqual([]);
    expect(suggestMusic(index, 'low')[1].detail).toBe('Marta Vey · Low Tide');
  });
});
