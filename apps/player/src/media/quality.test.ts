import { describe, expect, it } from 'vitest';
import { languagesOf, quality, versionText } from './quality';

describe('What a file is called', () => {
  it('names its picture, a cropped one too', () => {
    const of = (width: number, height: number) => quality({ width, height })?.short;
    expect([of(720, 480), of(1280, 720), of(1920, 800), of(1760, 1072), of(2560, 1440), of(3840, 1600), of(7680, 4320)]).toEqual(['SD', 'HD', 'FHD', 'FHD', '2K', '4K', '8K']);
    expect(quality({ width: null, height: null })).toBeNull();
  });

  it('calls a version by its lines, HDR and cut, or its file', () => {
    expect(versionText({ width: 3840, height: 2160, hdr: 'HDR10', edition: 'Extended', fileName: 'a.mkv' })).toBe('2160p · HDR10 · Extended');
    expect(versionText({ fileName: 'a.mkv' })).toBe('a.mkv');
  });

  it('names the languages of its tracks, each once', () => {
    expect(languagesOf('eng,jpn', null, 'ja,spa')).toEqual(['English', 'Japanese', 'Spanish']);
    expect(languagesOf(undefined)).toEqual([]);
  });
});
