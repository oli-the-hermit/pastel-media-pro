import { beforeEach, describe, expect, it, vi } from 'vitest';
import { perf, reportText, share, type EngineReport } from './perf';

const engine = (over: Partial<EngineReport> = {}): EngineReport => ({
  cores: 16,
  memoryMb: 32 * 1024,
  paintedMs: 880,
  starts: [],
  pictures: { count: 0, small: 0, sheets: 0, missing: 0, bytes: 0, totalMs: 0, slowestMs: 0 },
  reads: [],
  libraryAsks: 0,
  libraryKept: 0,
  wakes: 0,
  wakeSlowestMs: 0,
  ...over,
});

const start = (over: Partial<EngineReport['starts'][number]> = {}): EngineReport['starts'][number] => ({
  at: 0,
  checked: 4,
  asked: 9,
  started: 12,
  loaded: 140,
  picture: 310,
  shown: 420,
  resumed: true,
  kind: 'mkv',
  drive: 'usb hard disk',
  codec: 'hevc',
  width: 3840,
  height: 2160,
  hwdec: 'd3d11va',
  ...over,
});

beforeEach(() => {
  perf.reset();
  vi.useRealTimers();
});

describe('share', () => {
  it('gives the value a share of the list lies under', () => {
    const list = [5, 1, 3, 2, 4, 9, 7, 8, 6, 10];
    expect(share(list, 0.5)).toBe(6);
    expect(share(list, 0.95)).toBe(10);
    expect(share(list, 1)).toBe(10);
    expect(share([], 0.5)).toBe(0);
  });
});

describe('a start, as the window sees it', () => {
  it('counts from Play: what was read first, the engine’s answer, and the picture', () => {
    vi.useFakeTimers();
    const clock = vi.spyOn(performance, 'now');
    clock.mockReturnValue(1000);
    perf.playAsked();
    clock.mockReturnValue(1012);
    const answered = perf.loadAsked();
    clock.mockReturnValue(1043);
    answered(true);
    clock.mockReturnValue(1655);
    perf.pictureSeen();
    const text = reportText(engine({ starts: [start({ at: Date.now() + 3 })] }));
    expect(text).toContain('window: play to ask 12, ask to answer 31, play to picture seen 655');
    expect(text).toContain('mkv hevc 3840x2160, usb hard disk, resumed, decoded by d3d11va');
    expect(text).toContain('engine: checks 4, asked 9, file begun 12, headers read 140, picture set up 310, first frame 420');
    clock.mockRestore();
  });

  it('keeps no start for a file the engine refused, and a song has no picture', () => {
    perf.loadAsked()(false);
    expect(reportText(engine())).toContain('Starts (the newest 0):');
    perf.loadAsked()(true);
    expect(reportText(engine({ starts: [start({ at: Date.now(), kind: 'flac', codec: '', width: 0, height: 0, picture: null, resumed: false })] }))).toMatch(
      /1\. flac \? 0x0, usb hard disk, from its start.*play to picture seen \?/,
    );
  });

  it('finds its own starts among the engine’s by when they began', () => {
    // The engine took four files: the mini player asked for the second, and the last began too late to be the
    // window's third, which the engine does not know.
    const clock = vi.spyOn(Date, 'now');
    for (const at of [10_000, 30_000, 50_000]) {
      clock.mockReturnValue(at);
      perf.loadAsked()(true);
    }
    clock.mockRestore();
    const starts = [start({ at: 10_012, kind: 'avi' }), start({ at: 20_000, kind: 'mp4' }), start({ at: 30_004, kind: 'mkv' }), start({ at: 58_000, kind: 'webm' })];
    const lines = reportText(engine({ starts }))
      .split('\n')
      .filter((l) => /^\s+\d\./.test(l));
    expect(lines.map((l) => [l.trim().split(' ')[1], l.includes('window:'), l.includes('engine:')])).toEqual([
      ['avi', true, true],
      ['mp4', false, true],
      ['mkv', true, true],
      ['webm', false, true],
      ['not', true, false],
    ]);
  });
});

describe('the report', () => {
  it('says what the computer has, the library and the pictures served, in numbers only', () => {
    perf.libraryRead(142, () => 2.5 * 1024 * 1024);
    const text = reportText(
      engine({
        reads: [{ ms: 61, songs: 40, films: 1200, series: 43 }],
        libraryAsks: 7,
        libraryKept: 4,
        wakes: 12,
        wakeSlowestMs: 6400,
        pictures: { count: 842, small: 800, sheets: 2, missing: 1, bytes: 61 * 1024 * 1024, totalMs: 1684, slowestMs: 210 },
        work: {
          lanes: 4,
          whilePlaying: 1,
          kinds: [
            { kind: 'frames', count: 120, totalMs: 36_000, slowestMs: 1900, waitedMs: 4500 },
            { kind: 'tech', count: 0, totalMs: 0, slowestMs: 0, waitedMs: 0 },
          ],
        },
      }),
      new Date('2026-12-05T14:02:00Z'),
    );
    expect(text.split('\n')[0]).toMatch(/^Pastel Media Pro speed report \(.+, 2026-12-05 14:02 UTC\)$/);
    expect(text).toContain('Computer: 16 cores, 32 GB;');
    expect(text).toContain("880 ms from the program's start");
    expect(text).toContain('Library: 1243 films and series, 40 songs; asked 7 times (4 answered from memory); last read 142 ms in the window, 61 ms from the database; 2.5 MB as text');
    expect(text).toContain('Pictures served: 842 (800 small, 2 timeline sheets, 1 not there), 61.0 MB; 2.0 ms each, slowest 210 ms');
    expect(text).toContain('Files touched before Play (to wake their disk): 12; slowest 6400 ms');
    expect(text).toContain('Work behind the pages: 4 at once, 1 of what can wait while a video plays');
    expect(text).toContain('  pictures taken from videos: 120 done, 300 ms each, slowest 1900 ms; waited 4.5 s in all');
    expect(text).toContain('  files read for what is in them: 0 done, 0 ms each');
    expect(text).toContain('Scrolling: 0.0 s, 0 frames; 0% over 25 ms');
    // An engine from before Round Q says nothing of its work.
    expect(reportText(engine({}))).not.toContain('Work behind the pages');
  });

  it('counts the frames while something scrolls, and a stop of a second or more apart from them', () => {
    for (const took of [16, 17, 16, 30, 60, 29_317, 16]) perf.frameTook(took);
    expect(reportText(null)).toContain('Scrolling: 0.2 s, 6 frames; 33.3% over 25 ms, 16.7% over 50 ms, worst 60 ms; stops of a second or more 1; long tasks 0');
  });

  it('lists the keys and the controllers the input test saw', () => {
    expect(reportText(null)).toContain('Controllers seen: none');
    perf.keySeen('ArrowUp');
    perf.keySeen('ArrowUp');
    perf.keySeen('MediaPlayPause');
    perf.padSeen(0, { id: 'Xbox 360 Controller (XInput STANDARD GAMEPAD)', mapping: 'standard', buttons: 17, axes: 4 }, [0]);
    perf.padSeen(0, { id: 'Xbox 360 Controller (XInput STANDARD GAMEPAD)', mapping: 'standard', buttons: 17, axes: 4 }, [12, 1]);
    const text = reportText(null);
    expect(text).toContain('Keys seen: ArrowUp MediaPlayPause');
    expect(text).toContain('Controllers seen: Xbox 360 Controller (XInput STANDARD GAMEPAD) (standard, 17 buttons, 4 axes; pressed 0 1 12)');
  });

  it('works outside the desktop app, with what the window alone knows', () => {
    const text = reportText(null);
    expect(text).toContain('Computer: 0 cores, 0 GB;');
    expect(text).not.toContain('Pictures served');
  });
});
