/**
 * The test build's Logs page (LogsPage.tsx): what the page itself saw (its errors, rejected promises, console errors
 * and warnings, and the time of every call to the app) and what the app reports (src-tauri/src/dev_log.rs), in two
 * bounded rings. `installLogCapture` runs at start-up (main.tsx), only when VITE_PROJECT_STATUS is on.
 */

export type Level = 'debug' | 'info' | 'warn' | 'error';

export interface LogEntry {
  id: string;
  /** Milliseconds since 1970. */
  t: number;
  level: Level;
  area: string;
  message: string;
  /** `page` for what the window saw, `app` for what the Rust side reported. */
  source: 'page' | 'app';
}

export interface SpanEntry {
  id: string;
  /** When it ended, in milliseconds since 1970. */
  t: number;
  area: string;
  name: string;
  ms: number;
  items?: number | null;
  source: 'page' | 'app';
}

/** How many lines, and how many spans, are kept: the newest. */
export const KEPT = 5000;

/** The newest `cap` of what was pushed. */
export class Ring<T> {
  private list: T[] = [];
  constructor(readonly cap: number) {}
  push(...items: T[]): void {
    this.list.push(...items);
    if (this.list.length > this.cap) this.list.splice(0, this.list.length - this.cap);
  }
  items(): readonly T[] {
    return this.list;
  }
  clear(): void {
    this.list = [];
  }
  get size(): number {
    return this.list.length;
  }
}

type Listener = () => void;

/** The page's one store; `version` changes with every change, for `useSyncExternalStore`. */
export const logStore = {
  entries: new Ring<LogEntry>(KEPT),
  spans: new Ring<SpanEntry>(KEPT),
  version: 0,
  listeners: new Set<Listener>(),
};

let next = 1;
let pending = false;

/** Tells the page, at most four times a second (a burst of calls is one change). */
function changed(): void {
  logStore.version++;
  if (pending) return;
  pending = true;
  setTimeout(() => {
    pending = false;
    for (const l of logStore.listeners) l();
  }, 250);
}

export function subscribe(listener: Listener): () => void {
  logStore.listeners.add(listener);
  return () => logStore.listeners.delete(listener);
}

export function addEntry(level: Level, area: string, message: string, source: LogEntry['source'] = 'page', t = Date.now()): void {
  logStore.entries.push({ id: `${source[0]}${next++}`, t, level, area, message, source });
  changed();
}

export function addSpan(area: string, name: string, ms: number, items: number | null = null, source: SpanEntry['source'] = 'page', t = Date.now()): void {
  logStore.spans.push({ id: `${source[0]}${next++}`, t, area, name, ms, items, source });
  changed();
}

/** What the app reported since the last time (`dev_log_since`). */
export interface AppLog {
  entries: { id: number; t: number; level: Level; area: string; message: string }[];
  spans: { id: number; t: number; area: string; name: string; ms: number; items?: number | null }[];
  last: number;
}

export function addAppLog(log: AppLog): void {
  if (!log.entries.length && !log.spans.length) return;
  logStore.entries.push(...log.entries.map((e) => ({ ...e, id: `a${e.id}`, source: 'app' as const })));
  logStore.spans.push(...log.spans.map((s) => ({ ...s, id: `a${s.id}`, source: 'app' as const })));
  changed();
}

export function clearLog(): void {
  logStore.entries.clear();
  logStore.spans.clear();
  changed();
}

/** Which part of the app a command belongs to, by its name. */
export function areaOf(cmd: string): string {
  if (/^(engine_|choice_|open_|wake_)/.test(cmd)) return 'player';
  if (/^(library_image|library_cover|open_cover|frames_|scrub_|picture|image_)/.test(cmd)) return 'pictures';
  if (/^(online_|music_(lookup|search|set_match|album|editions|set_edition|look))/.test(cmd)) return 'online';
  if (/^(library_|import_|places_|history_|saved_|watchlist|playlist|organise_|label_|collection_|clip|extra_|files_|episode_|version_|file_|place_|removed_|video_|edit_|look_|title_|person_|people_|known_|music_)/.test(cmd)) return 'library';
  if (/^plugin:/.test(cmd)) return 'window';
  return 'ipc';
}

/** Words for what was thrown. */
export function describe(value: unknown): string {
  if (value instanceof Error) return value.stack ? `${value.message}\n${value.stack.split('\n').slice(1, 4).join('\n')}` : value.message;
  if (typeof value === 'string') return value;
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

interface Internals {
  invoke: (cmd: string, args?: unknown, options?: unknown) => Promise<unknown>;
}

let installed = false;

/**
 * Starts listening: the window's errors and rejected promises, `console.error` and `console.warn`, and the time of
 * every call to the app (the calls of these pages themselves, `dev_*`, and Tauri's own event plumbing are left out).
 */
export function installLogCapture(): void {
  if (installed) return;
  installed = true;
  window.addEventListener('error', (e) => addEntry('error', 'page', e.error ? describe(e.error) : `${e.message} (${e.filename}:${e.lineno})`));
  window.addEventListener('unhandledrejection', (e) => addEntry('error', 'page', `Unhandled rejection: ${describe(e.reason)}`));
  for (const level of ['error', 'warn'] as const) {
    const original = console[level].bind(console);
    console[level] = (...args: unknown[]) => {
      original(...args);
      addEntry(level, 'console', args.map(describe).join(' '));
    };
  }
  const internals = (window as unknown as { __TAURI_INTERNALS__?: Internals }).__TAURI_INTERNALS__;
  if (!internals?.invoke) return;
  const invoke = internals.invoke.bind(internals);
  internals.invoke = async (cmd, args, options) => {
    if (cmd.startsWith('dev_') || cmd.startsWith('plugin:event|')) return invoke(cmd, args, options);
    const began = performance.now();
    try {
      return await invoke(cmd, args, options);
    } catch (e) {
      addEntry('warn', areaOf(cmd), `${cmd} failed: ${describe(e)}`);
      throw e;
    } finally {
      addSpan(areaOf(cmd), cmd, Math.round((performance.now() - began) * 10) / 10);
    }
  };
}
