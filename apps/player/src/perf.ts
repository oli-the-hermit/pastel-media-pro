/**
 * Speed, measured (Plan 8, Round K): what the window sees of a video's start, how fast pictures arrive, how smooth
 * scrolling is, how long the library takes to come, and which keys and controllers reach the window. Numbers only:
 * no file name or title is kept, so the report can be copied and sent as it is. The Rust side (`perf.rs`) keeps
 * the engine's steps and what the computer has; `speedReport()` puts both together as text.
 */
import { isDesktop } from '@pastel-studio/desktop';
import { version } from '../package.json';
import { strings } from './strings';

const now = () => performance.now();
/** How many of anything are kept: the newest. */
const KEPT = 20;
const keep = <T>(list: T[], item: T, most = KEPT) => {
  list.push(item);
  if (list.length > most) list.shift();
};

/** One start as the window saw it, in milliseconds. */
export interface WindowStart {
  /** From Play to asking the engine: what was read first (where it was left, the tracks chosen before). */
  reads: number;
  /** From asking the engine to its answer. */
  answer: number;
  /** From Play to the page noticing the picture; null for a song, or a video left before it showed. */
  seen: number | null;
}

/** One start as the engine saw it (`perf.rs`), in milliseconds from the engine being asked. */
export interface EngineStart {
  /** When it began, in milliseconds of the clock: a start of the window is this one when it asked just before. */
  at: number;
  checked: number;
  asked: number | null;
  started: number | null;
  loaded: number | null;
  picture: number | null;
  shown: number | null;
  resumed: boolean;
  kind: string;
  drive: string;
  codec: string;
  width: number;
  height: number;
  hwdec: string;
}

export interface EngineReport {
  cores: number;
  memoryMb: number;
  paintedMs: number | null;
  starts: EngineStart[];
  pictures: { count: number; small: number; sheets: number; missing: number; bytes: number; totalMs: number; slowestMs: number };
  reads: { ms: number; songs: number; films: number; series: number }[];
  libraryAsks: number;
  libraryKept: number;
  /** Files touched before they were played, so that their disk is awake (wake.rs), and the slowest of them. */
  wakes: number;
  wakeSlowestMs: number;
  /** The work behind the pages (work.rs): how many pieces run at once and, by kind, what was done. */
  work?: { lanes: number; whilePlaying: number; kinds: { kind: string; count: number; totalMs: number; slowestMs: number; waitedMs: number }[] } | null;
}

export interface Pad {
  id: string;
  mapping: string;
  buttons: number;
  axes: number;
  /** The buttons that were pressed at least once, by their number. */
  pressed: number[];
}

interface State {
  click: number;
  starts: (WindowStart & { from: number; at: number })[];
  /** How long each picture took to arrive, the newest 4,000. */
  pictures: number[];
  pictureCount: number;
  /** Pictures that finished arriving in each second, to find the busiest one. */
  perSecond: Map<number, number>;
  busiest: number;
  scroll: { ms: number; frames: number; late: number; veryLate: number; worst: number; stops: number };
  longTasks: number;
  reads: number[];
  librarySize: () => number;
  firstPaint: number | null;
  keys: string[];
  pads: Map<number, Pad>;
}

const fresh = (): State => ({
  click: 0,
  starts: [],
  pictures: [],
  pictureCount: 0,
  perSecond: new Map(),
  busiest: 0,
  scroll: { ms: 0, frames: 0, late: 0, veryLate: 0, worst: 0, stops: 0 },
  longTasks: 0,
  reads: [],
  librarySize: () => 0,
  firstPaint: null,
  keys: [],
  pads: new Map(),
});

let state = fresh();

/** A frame that took longer than this is late (a 60 Hz screen draws one every 16.7 ms), or very late. */
const LATE_MS = 25;
const VERY_LATE_MS = 50;
/** Frames are counted until this long after the last scroll. */
const SCROLL_REST_MS = 300;
/** A gap this long is no frame: the window stood still. It is counted on its own, so it does not hide the rest. */
const STOP_MS = 1000;

/** One frame while something scrolled took this long. */
function frameTook(took: number) {
  const s = state.scroll;
  if (took >= STOP_MS) {
    s.stops += 1;
    return;
  }
  s.ms += took;
  s.frames += 1;
  if (took > LATE_MS) s.late += 1;
  if (took > VERY_LATE_MS) s.veryLate += 1;
  s.worst = Math.max(s.worst, took);
}

/** The engine's start is the window's when the engine began on it within this long after the window asked. */
const SAME_START_MS = 2000;

/** The picture address of the cache (Rust `art.rs`): what counts as a picture here. */
const isPicture = (url: string) => url.includes('pmp-art');

function pictureArrived(e: PerformanceEntry) {
  if (!isPicture(e.name)) return;
  state.pictureCount += 1;
  keep(state.pictures, e.duration, 4000);
  const second = Math.floor((e.startTime + e.duration) / 1000);
  const count = (state.perSecond.get(second) ?? 0) + 1;
  state.perSecond.set(second, count);
  state.busiest = Math.max(state.busiest, count);
  if (state.perSecond.size > 120) for (const k of state.perSecond.keys()) if (k < second - 60) state.perSecond.delete(k);
}

let installed = false;

/** Starts watching: once, in the main window. Costs nothing while nothing happens. */
function install() {
  if (installed || typeof window === 'undefined') return;
  installed = true;
  const observe = (type: string, each: (e: PerformanceEntry) => void) => {
    try {
      new PerformanceObserver((list) => list.getEntries().forEach(each)).observe({ type, buffered: true });
    } catch {
      /* this browser does not report that kind */
    }
  };
  observe('resource', pictureArrived);
  observe('longtask', () => (state.longTasks += 1));
  observe('paint', (e) => {
    if (e.name === 'first-contentful-paint') state.firstPaint = e.startTime;
  });

  // Frames while something scrolls: counted from the first scroll until the page has rested.
  let last = 0;
  let lastScroll = 0;
  let running = false;
  // A hidden window draws no frames: the gap until it shows again is not the app standing still.
  let wasHidden = false;
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) wasHidden = true;
  });
  const frame = (t: number) => {
    if (t - lastScroll > SCROLL_REST_MS) {
      running = false;
      return;
    }
    if (!wasHidden) frameTook(t - last);
    wasHidden = false;
    last = t;
    requestAnimationFrame(frame);
  };
  document.addEventListener(
    'scroll',
    () => {
      lastScroll = now();
      if (running) return;
      running = true;
      requestAnimationFrame((t) => {
        last = t;
        requestAnimationFrame(frame);
      });
    },
    { capture: true, passive: true },
  );

  // The Rust side counts from the program's start: tell it when the window has painted.
  requestAnimationFrame(() => requestAnimationFrame(() => void invoke('perf_painted').catch(() => {})));
}

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!isDesktop()) throw new Error('not the desktop app');
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

export const perf = {
  install,
  /** Play was asked for: a click, a key, the next episode. A film in parts asks twice; the first one counts. */
  playAsked() {
    if (!state.click || now() - state.click > 10_000) state.click = now();
  },
  /** The engine is about to be asked for a file. Call what it returns with whether the engine took it. */
  loadAsked(): (taken: boolean) => void {
    const asked = now();
    const at = Date.now();
    const from = state.click || asked;
    state.click = 0;
    return (taken) => {
      if (taken) keep(state.starts, { from, at, reads: asked - from, answer: now() - asked, seen: null });
    };
  },
  /** The page noticed the picture of the video that was asked for last. */
  pictureSeen() {
    const s = state.starts[state.starts.length - 1];
    if (s && s.seen === null) s.seen = now() - s.from;
  },
  /** The library arrived after this long; `size` says how large it is as text, asked only when a report is made. */
  libraryRead(ms: number, size: () => number) {
    keep(state.reads, ms);
    state.librarySize = size;
  },
  /** A key reached the window (the input test). */
  keySeen(key: string) {
    if (!state.keys.includes(key)) keep(state.keys, key, 60);
  },
  /** A controller the window can read (the input test). */
  padSeen(index: number, pad: Omit<Pad, 'pressed'>, pressed: number[]) {
    const known = state.pads.get(index);
    const all = new Set([...(known?.id === pad.id ? known.pressed : []), ...pressed]);
    state.pads.set(index, { ...pad, pressed: [...all].sort((a, b) => a - b) });
  },
  /** One frame while something scrolled (called by the watcher `install` sets up). */
  frameTook,
  /** For the tests: forget everything. */
  reset() {
    state = fresh();
  },
};

/** The value under which this share of the list lies (0.5: the median). */
export function share(list: number[], part: number): number {
  if (list.length === 0) return 0;
  const sorted = [...list].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * part))];
}

const round = (n: number | null | undefined) => (n === null || n === undefined ? '?' : String(Math.round(n)));
const percent = (part: number, whole: number) => (whole === 0 ? '0' : ((part / whole) * 100).toFixed(1));

/** The report as text: what `speedReport` copies. `engine` is null outside the desktop app. */
export function reportText(engine: EngineReport | null, at = new Date()): string {
  const t = strings.speed;
  const lines: string[] = [];
  lines.push(t.title(version, at.toISOString().slice(0, 16).replace('T', ' ')));
  const zoom = typeof window === 'undefined' ? 1 : window.devicePixelRatio;
  const size = typeof window === 'undefined' ? '?' : `${window.innerWidth}x${window.innerHeight}`;
  lines.push(t.computer(engine?.cores ?? 0, engine ? Math.round(engine.memoryMb / 1024) : 0, size, zoom));
  lines.push(t.launch(round(state.firstPaint), round(engine?.paintedMs)));

  const lastRead = engine?.reads[engine.reads.length - 1];
  lines.push(
    t.library(
      lastRead ? lastRead.films + lastRead.series : 0,
      lastRead?.songs ?? 0,
      engine?.libraryAsks ?? state.reads.length,
      engine?.libraryKept ?? 0,
      round(state.reads[state.reads.length - 1]),
      round(lastRead?.ms),
      (state.librarySize() / (1024 * 1024)).toFixed(1),
    ),
  );
  if (state.reads.length > 1) lines.push(t.libraryAll(state.reads.map(round).join(', ')));

  // The engine keeps a start for every file it took, whoever asked (this window, the mini player, a page since
  // reloaded). One of this window's starts is the engine's when the engine began on it right after the window asked.
  const mine = [...state.starts];
  const rows: { e?: EngineStart; w?: WindowStart }[] = (engine?.starts ?? []).map((e) => {
    const i = mine.findIndex((w) => e.at - w.at > -50 && e.at - w.at < SAME_START_MS);
    return { e, w: i < 0 ? undefined : mine.splice(i, 1)[0] };
  });
  rows.push(...mine.map((w) => ({ w })));
  lines.push(t.starts(rows.length));
  for (const [i, { e, w }] of rows.entries()) {
    const what = e ? t.startWhat(e.kind, e.codec, e.width, e.height, e.drive, e.resumed, e.hwdec) : t.startUnknown;
    const window_ = w ? t.startWindow(round(w.reads), round(w.answer), round(w.seen)) : '';
    const steps = e ? t.startEngine(round(e.checked), round(e.asked), round(e.started), round(e.loaded), round(e.picture), round(e.shown)) : '';
    lines.push(`  ${i + 1}. ${[what, window_, steps].filter(Boolean).join('; ')}`);
  }

  if (engine) lines.push(t.wakes(engine.wakes ?? 0, round(engine.wakeSlowestMs)));
  if (engine?.work) {
    lines.push(t.work(engine.work.lanes, engine.work.whilePlaying));
    for (const k of engine.work.kinds) {
      lines.push(t.workKind(t.workKinds[k.kind] ?? k.kind, k.count, k.count ? round(k.totalMs / k.count) : '0', round(k.slowestMs), (k.waitedMs / 1000).toFixed(1)));
    }
  }

  lines.push(t.pictures(state.pictureCount, round(share(state.pictures, 0.5)), round(share(state.pictures, 0.95)), round(share(state.pictures, 1)), state.busiest));
  if (engine) {
    const p = engine.pictures;
    lines.push(t.picturesServed(p.count, p.small, p.sheets, p.missing, (p.bytes / (1024 * 1024)).toFixed(1), p.count ? (p.totalMs / p.count).toFixed(1) : '0', round(p.slowestMs)));
  }
  const s = state.scroll;
  lines.push(t.scrolling((s.ms / 1000).toFixed(1), s.frames, percent(s.late, s.frames), percent(s.veryLate, s.frames), round(s.worst), s.stops, state.longTasks));
  lines.push(t.keys(state.keys.join(' ')));
  const pads = [...state.pads.values()];
  lines.push(pads.length === 0 ? t.noPads : t.pads(pads.map((p) => t.pad(p.id, p.mapping, p.buttons, p.axes, p.pressed.join(' '))).join('; ')));
  return lines.join('\n');
}

/** The report, with the engine's part when this is the desktop app. */
export async function speedReport(): Promise<string> {
  const engine = await invoke<EngineReport>('perf_report').catch(() => null);
  return reportText(engine);
}
