import { describe, expect, it } from 'vitest';
import type { Play } from './history';
import type { LibPart, LibVideo } from './library';
import { asPart, copyPaths, currentPart, filesOf, hasFile, nextPart, partsOf, playFor } from './parts';
import { leftOf, videoState } from './streaming';

const part = (n: number, more: Partial<LibPart> = {}): LibPart => ({ id: `v${n}`, path: `D:/Films/Stalker CD${n}.avi`, fileName: `Stalker CD${n}.avi`, duration: 4000, size: 700, missing: false, ...more });
const film = (parts: LibPart[], more: Partial<LibVideo> = {}): LibVideo => ({
  id: parts[0].id,
  title: 'Stalker',
  year: 1979,
  season: null,
  episode: null,
  episodeTitle: null,
  fileName: parts[0].fileName,
  path: parts[0].path,
  duration: parts.reduce((sum, p) => sum + (p.duration ?? 0), 0),
  parts,
  ...more,
});
const play = (n: number, more: Partial<Play> = {}): Play => ({ path: `D:/Films/Stalker CD${n}.avi`, position: 0, duration: 4000, finished: false, count: 1, lastPlayedAt: n, ...more });
const history = (...plays: Play[]) => new Map(plays.map((p) => [p.path, p]));

const two = film([part(1), part(2)]);
const three = film([part(1), part(2), part(3)]);

describe('A film in several files', () => {
  it('is one title with every file its own', () => {
    expect(partsOf(two)?.length).toBe(2);
    expect(partsOf({ ...two, parts: [part(1)] })).toBeNull();
    expect(partsOf({ ...two, parts: undefined })).toBeNull();
    expect(filesOf(two).map((f) => f.id)).toEqual(['v1', 'v2']);
    expect(copyPaths(two)).toEqual(['D:/Films/Stalker CD1.avi', 'D:/Films/Stalker CD2.avi']);
    expect(hasFile(two, { id: 'v2' }) && hasFile(two, { path: 'D:/Films/Stalker CD2.avi' }) && !hasFile(two, { id: 'v9' })).toBe(true);
    // Two copies, one of them in parts: each file once
    const copy = { id: 'v7', path: 'D:/Films/Stalker 1080p.mkv', fileName: 'Stalker 1080p.mkv', duration: 8000, width: 1920, height: 1080, size: 9, missing: false, edition: null };
    const withVersions = { ...two, versions: [copy, { ...copy, id: 'v1', path: two.path, fileName: two.fileName, parts: two.parts }] };
    expect(filesOf(withVersions).map((f) => f.id)).toEqual(['v7', 'v1', 'v2']);
    // One file is itself
    const one = { ...two, parts: undefined };
    expect(filesOf(one).map((f) => f.path)).toEqual([two.path]);
    expect(copyPaths(one)).toEqual([two.path]);
  });

  it('plays as its parts, each the film with that file', () => {
    const second = asPart(two, 1);
    expect([second.id, second.path, second.duration, second.title, second.part]).toEqual(['v2', 'D:/Films/Stalker CD2.avi', 4000, 'Stalker', { index: 1, of: 2 }]);
    expect(nextPart(second)).toBeNull();
    expect(nextPart(second, -1)?.path).toBe('D:/Films/Stalker CD1.avi');
    // A part that can't be found is passed over; the film itself has no part before or after it
    const gap = film([part(1), part(2, { missing: true }), part(3)]);
    expect(nextPart(asPart(gap, 0))?.part?.index).toBe(2);
    expect(nextPart(two)).toBeNull();
  });

  it('goes on with the part it was left in, and with the next one once that was seen', () => {
    expect(currentPart(three.parts!, history())).toBe(0);
    expect(currentPart(three.parts!, history(play(1, { position: 900 })))).toBe(0);
    expect(currentPart(three.parts!, history(play(1, { finished: true })))).toBe(1);
    expect(currentPart(three.parts!, history(play(1, { finished: true }), play(2, { position: 5 })))).toBe(1);
    expect(currentPart(three.parts!, history(play(1, { finished: true }), play(2, { finished: true }), play(3, { finished: true })))).toBe(2);
    // Watched again from the first part, after the whole film was seen
    expect(currentPart(three.parts!, history(play(1, { position: 300, lastPlayedAt: 9 }), play(2, { finished: true }), play(3, { finished: true })))).toBe(0);
    // Said not to be watched: every part back at its start, so the film starts at its first
    expect(currentPart(three.parts!, history(play(1), play(2), play(3)))).toBe(0);
    // Opened at its second part by hand and left well into it: it goes on there
    expect(currentPart(three.parts!, history(play(2, { position: 600 })))).toBe(1);
  });

  it('was watched as one film: its place in the whole of it, and finished with its last part', () => {
    expect(playFor(two, history())).toBeUndefined();
    const first = playFor(two, history(play(1, { position: 900 })));
    expect([first?.position, first?.duration, first?.finished]).toEqual([900, 8000, false]);
    expect(videoState(two, history(play(1, { position: 900 })))).toBe('progress');
    expect(leftOf(two, history(play(1, { position: 900 })))).toBe(7100);
    // The first part seen: the film is half-way, at the start of its second
    const half = history(play(1, { position: 3990, finished: true }));
    expect([playFor(two, half)?.position, videoState(two, half), leftOf(two, half)]).toEqual([4000, 'progress', 4000]);
    const second = history(play(1, { finished: true }), play(2, { position: 1000 }));
    expect([playFor(two, second)?.position, playFor(two, second)?.lastPlayedAt]).toEqual([5000, 2]);
    // Its last part seen, or every part marked: the film is watched
    const done = history(play(1, { finished: true }), play(2, { finished: true }));
    expect([playFor(two, done)?.finished, playFor(two, done)?.position, videoState(two, done)]).toEqual([true, 8000, 'watched']);
    const marked = history(play(1, { finished: true, count: 0, lastPlayedAt: 0 }), play(2, { finished: true, count: 0, lastPlayedAt: 0 }));
    expect(videoState(two, marked)).toBe('watched');
    // Said not to be watched after that: nothing of it is in progress
    expect(videoState(two, history(play(1), play(2)))).toBe('unwatched');
    // A part as it plays is that file alone
    expect(playFor(asPart(two, 1), second)?.position).toBe(1000);
    // A film in one file is its file's own play
    expect(playFor({ ...two, parts: undefined }, second)?.finished).toBe(true);
  });
});
