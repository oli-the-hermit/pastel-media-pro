import { describe, expect, it } from 'vitest';
import { folderOf, guessNumbers } from './corrections';

describe('guessNumbers', () => {
  it.each([
    ['Dark.S01E05.1080p.mkv', 1, 5],
    ['Show 2x07 Title.avi', 2, 7],
    ['[group] My Anime - 12 (BD 1080p x264 FLAC).mkv', null, 12],
    ['Episode 3 [A1B2C3D4].mkv', null, 3],
    ['04 - The beginning.mp4', null, 4],
    ['My.Show.2004.720p.x265.mkv', null, null],
    ['No number at all.mkv', null, null],
    ['The Devils 1971 1080p 35mm 4K Scan AVC FLAC1.0.mkv', null, null],
  ])('%s', (name, season, episode) => {
    expect(guessNumbers(name)).toEqual({ season, episode });
  });
});

it('folderOf keeps the folder of either kind of path', () => {
  expect(folderOf('D:\\Videos\\Show\\01.mkv')).toBe('D:\\Videos\\Show');
  expect(folderOf('/home/show/01.mkv')).toBe('/home/show');
});
