import { describe, expect, it } from 'vitest';
import type { LibVideo } from './library';
import { describeTrack, findTrack, languageName, neighbour, shownChapters, skipsOf, startLanguages, trackLabel, upNextFrom, type Track } from './watching';

const track = (more: Partial<Track>): Track => ({ id: 1, kind: 'audio', language: null, title: null, codec: null, channels: null, selected: false, external: false, forced: false, ...more });
const episode = (season: number | null, n: number, more: Partial<LibVideo> = {}): LibVideo => ({
  id: `${season}-${n}`, title: 'Trigun', year: null, season, episode: n, episodeTitle: null, fileName: `${n}.mkv`, path: `D:/${season}/${n}.mkv`, ...more,
});

describe('Languages and tracks', () => {
  it('names a language by any of its codes', () => {
    expect(languageName('jpn')).toBe('Japanese');
    expect(languageName('fre')).toBe('French');
    expect(languageName('de')).toBe('German');
  });

  it('says what a track is, and only what it says of itself', () => {
    expect(trackLabel(track({ language: 'eng', channels: '5.1(side)' }), 0)).toBe('English · 5.1');
    expect(trackLabel(track({ language: 'eng', title: 'English', channels: 'stereo' }), 0)).toBe('English');
    expect(trackLabel(track({ language: 'eng', title: 'Commentary' }), 0)).toBe('English · Commentary');
    expect(trackLabel(track({}), 1)).toBe('Track 2');
  });

  it('finds the track another episode was watched with: language, then title, then place', () => {
    const subs = [
      track({ id: 1, kind: 'sub', language: 'eng', title: 'Signs & Songs' }),
      track({ id: 2, kind: 'sub', language: 'eng', title: 'Full' }),
      track({ id: 3, kind: 'sub', language: 'spa' }),
    ];
    expect(findTrack(subs, 'sub', describeTrack(subs, subs[1]))?.id).toBe(2);
    expect(findTrack([...subs].reverse(), 'sub', { language: 'en', title: 'Full', index: 0 })?.id).toBe(2);
    expect(findTrack(subs, 'sub', { language: 'eng', title: 'Other', index: 1 })?.id).toBe(2);
    expect(findTrack(subs, 'sub', { language: 'fre', title: 'Full', index: 1 })).toBeNull();
    expect(findTrack(subs, 'audio', { language: 'eng', title: null, index: 0 })).toBeNull();
    // No language at all: the title or the place says it
    expect(findTrack([track({ id: 4 }), track({ id: 5 })], 'audio', { language: null, title: null, index: 1 })?.id).toBe(5);
  });

  it('starts a file with what was chosen for the title, or else with Settings', () => {
    expect(startLanguages(null, '', '')).toEqual({ audio: '', subtitles: '', subtitles_off: false });
    expect(startLanguages(null, 'ja', 'off')).toEqual({ audio: 'ja,jpn', subtitles: '', subtitles_off: true });
    expect(startLanguages({ audio: { language: 'eng', title: null, index: 0 }, subtitles: { language: 'spa', title: null, index: 0 } }, 'ja', 'off')).toEqual({ audio: 'eng', subtitles: 'spa', subtitles_off: false });
    expect(startLanguages({ audio: null, subtitles: 'off' }, '', 'en').subtitles_off).toBe(true);
  });
});

describe('Chapters', () => {
  const anime = [
    { start: 0, title: 'Intro' }, { start: 60, title: 'OP' }, { start: 150, title: 'Part A' }, { start: 700, title: 'Part B' }, { start: 1300, title: 'ED' }, { start: 1390, title: 'Preview' },
  ];

  it('shows them when there are some, with a number for one that has no name', () => {
    expect(shownChapters([{ start: 0, title: 'All' }])).toEqual([]);
    expect(shownChapters([{ start: 0, title: '' }, { start: 9, title: '00:00:09.000' }, { start: 20, title: 'The end' }]).map((c) => c.title)).toEqual(['Chapter 1', 'Chapter 2', 'The end']);
  });

  it('skips an opening and credits something follows, never the story called Intro', () => {
    expect(skipsOf(anime, 1420)).toEqual([{ kind: 'intro', from: 60, to: 150 }, { kind: 'credits', from: 1300, to: 1390 }]);
    expect(skipsOf([{ start: 0, title: 'Recap' }, { start: 40, title: 'Intro' }, { start: 100, title: 'One' }], 2000).map((s) => s.kind)).toEqual(['recap', 'intro']);
    // Too long to be an opening, and a film's own chapter names
    expect(skipsOf([{ start: 0, title: 'Opening' }, { start: 900, title: 'Two' }], 5000)).toEqual([]);
    expect(skipsOf([{ start: 0, title: 'The opening of the door' }, { start: 90, title: 'Credit where due' }, { start: 120, title: 'x' }], 5000)).toEqual([]);
  });

  it('brings the next one up where the credits start, or for the last seconds', () => {
    expect(upNextFrom(1420, anime)).toBe(1410);
    expect(upNextFrom(1420, anime.slice(0, 5))).toBe(1300);
    expect(upNextFrom(6, [])).toBe(0);
  });
});

describe('What plays next', () => {
  it('goes on with the next episode and season, not with a copy, a lost file or the specials', () => {
    const list = [episode(1, 1), episode(1, 1, { path: 'D:/copy.mkv' }), episode(1, 2, { missing: true }), episode(1, 3), episode(2, 1), episode(0, 1), episode(0, 2)];
    expect(neighbour(list, list[0])?.id).toBe('1-3');
    expect(neighbour(list, list[3])?.id).toBe('2-1');
    expect(neighbour(list, list[4])).toBeNull();
    expect(neighbour(list, list[5])?.id).toBe('0-2');
    expect(neighbour(list, list[3], -1)?.id).toBe('1-1');
    expect(neighbour(list, episode(9, 9))).toBeNull();
    // Another copy of an episode plays than the one the list shows it by: it is found by its files
    const copies = { id: 'a', path: 'D:/1/3 big.mkv', fileName: '3 big.mkv', duration: 1, width: 1, height: 1, size: 1, missing: false, edition: null };
    const two = episode(1, 3, { path: 'D:/1/3 big.mkv', versions: [copies, { ...copies, id: 'b', path: 'D:/1/3 small.mkv', fileName: '3 small.mkv' }] });
    const series = [episode(1, 2), two, episode(1, 4)];
    expect(neighbour(series, { ...two, id: 'elsewhere', path: 'D:/1/3 small.mkv' })?.id).toBe('1-4');
    expect(neighbour(series, { ...two, id: 'elsewhere', path: 'D:/1/3 small.mkv' }, -1)?.id).toBe('1-2');
  });
});
