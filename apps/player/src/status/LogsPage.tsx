/**
 * "Logs", a page of the test build only (shell/pages.tsx): what the app and this window did, live (logStore.ts and
 * src-tauri/src/dev_log.rs); every call's and every job's time; the numbers per operation; and saved runs compared,
 * to see what a change did to the speed. Saved runs go to `logs/` of the notes' folder, which git ignores.
 */
import { useCallback, useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import {
  BrowseLayout, Button, EmptyState, IconButton, IconCopy, IconPause, IconPlay, IconTrash, SearchField, SegmentedControl, Select, TextInput,
} from '@pastel-studio/react';
import { canRead } from './data';
import { addAppLog, clearLog, logStore, subscribe, type AppLog, type Level, type LogEntry, type SpanEntry } from './logStore';
import { compare, sortStats, stats, type SortKey, type Stat } from './logStats';
import { statusStrings } from './statusStrings';
import './status.css';
import './logs.css';

const words = statusStrings.logs;

type View = 'live' | 'timings' | 'stats' | 'compare';
const VIEWS = (['live', 'timings', 'stats', 'compare'] as const).map((value) => ({ value, label: words.views[value] }));
const LEVELS: Record<string, Level[]> = { all: ['debug', 'info', 'warn', 'error'], info: ['info', 'warn', 'error'], warn: ['warn', 'error'], error: ['error'] };
/** Shown at most, newest first: the rest is a scroll nobody makes. */
const SHOWN = 1000;

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

function useLog() {
  const version = useSyncExternalStore(subscribe, () => logStore.version);
  return { version, entries: logStore.entries.items(), spans: logStore.spans.items() };
}

/** The app's last line already in the store: kept with the store, for as long as this window lives. */
let after = 0;

/** What the app reported, read every second while the page is open (and not paused). */
function useAppLog(paused: boolean) {
  useEffect(() => {
    if (paused || !canRead()) return;
    let live = true;
    const read = async () => {
      try {
        const log = await call<AppLog>('dev_log_since', { after });
        if (!live) return;
        // The app was started again: its numbers start over.
        if (log.last < after) {
          after = 0;
          return;
        }
        after = log.last;
        addAppLog(log);
      } catch {
        // Not there (a plain browser): only the window's side shows.
      }
    };
    void read();
    const timer = window.setInterval(() => void read(), 1000);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [paused]);
}

const time = (t: number) => new Date(t).toLocaleTimeString(undefined, { hour12: false }) + `.${String(t % 1000).padStart(3, '0')}`;
const line = (e: LogEntry) => `${new Date(e.t).toISOString()} ${e.level.toUpperCase()} [${e.area}] ${e.message}`;

export default function LogsPage() {
  const [view, setView] = useState<View>('live');
  const [paused, setPaused] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  useAppLog(paused);
  const log = useLog();

  const clear = useCallback(() => {
    clearLog();
    if (canRead()) void call('dev_log_clear').catch(() => undefined);
  }, []);

  const toolbar = (
    <div className="mp-toolbar-line">
      <SegmentedControl options={VIEWS} value={view} onChange={setView} ariaLabel={words.viewsLabel} />
      <div className="mp-toolbar-end">
        {note ? <span className="mp-status-muted">{note}</span> : undefined}
        <IconButton label={paused ? words.resume : words.pause} pressed={paused} onClick={() => setPaused((p) => !p)}>
          {paused ? <IconPlay /> : <IconPause />}
        </IconButton>
        <IconButton label={words.clear} onClick={clear}>
          <IconTrash />
        </IconButton>
      </div>
    </div>
  );

  let content;
  if (view === 'live') content = <Live entries={log.entries} version={log.version} paused={paused} onNote={setNote} />;
  else if (view === 'timings') content = <Timings spans={log.spans} version={log.version} />;
  else if (view === 'stats') content = <Statistics spans={log.spans} version={log.version} onNote={setNote} />;
  else content = <Compare spans={log.spans} version={log.version} />;

  return (
    <BrowseLayout label={words.views[view]} toolbar={toolbar} scroll="inside">
      {canRead() ? undefined : <p className="mp-status-muted">{words.noApp}</p>}
      {content}
    </BrowseLayout>
  );
}

function Live({ entries, version, paused, onNote }: { entries: readonly LogEntry[]; version: number; paused: boolean; onNote: (n: string) => void }) {
  const [level, setLevel] = useState('all');
  const [area, setArea] = useState('');
  const [query, setQuery] = useState('');
  // While paused, the list stays as it was: what comes meanwhile is kept and shows on resume.
  const [frozen, setFrozen] = useState<readonly LogEntry[] | null>(null);
  useEffect(() => setFrozen(paused ? [...entries] : null), [paused]); // eslint-disable-line react-hooks/exhaustive-deps
  const source = frozen ?? entries;

  const areas = useMemo(() => [...new Set(source.map((e) => e.area))].sort(), [source, version]); // eslint-disable-line react-hooks/exhaustive-deps
  const shown = useMemo(() => {
    const levels = LEVELS[level] ?? LEVELS.all!;
    const q = query.trim().toLowerCase();
    const out: LogEntry[] = [];
    for (let i = source.length - 1; i >= 0 && out.length < SHOWN; i--) {
      const e = source[i]!;
      if (!levels.includes(e.level) || (area && e.area !== area)) continue;
      if (q && !`${e.area} ${e.message}`.toLowerCase().includes(q)) continue;
      out.push(e);
    }
    return out;
  }, [source, level, area, query, version]); // eslint-disable-line react-hooks/exhaustive-deps

  const copy = () => {
    void navigator.clipboard.writeText([...shown].reverse().map(line).join('\n')).then(() => onNote(words.copied(shown.length)));
  };

  return (
    <div className="mp-logs">
      <div className="mp-logs-filters">
        <Select value={level} onChange={setLevel} options={Object.keys(LEVELS).map((value) => ({ value, label: words.levels[value] }))} className="mp-logs-select" ariaLabel={words.levelLabel} />
        <Select value={area} onChange={setArea} options={[{ value: '', label: words.allAreas }, ...areas.map((a) => ({ value: a, label: a }))]} className="mp-logs-select" ariaLabel={words.areaLabel} />
        <SearchField value={query} onChange={setQuery} placeholder={words.search} className="mp-logs-search" />
        <span className="mp-status-muted">{words.count(shown.length, source.length)}</span>
        <IconButton label={words.copy} onClick={copy} disabled={!shown.length}>
          <IconCopy />
        </IconButton>
      </div>
      {paused ? <p className="mp-status-muted">{words.paused}</p> : undefined}
      {shown.length ? (
        <div className="mp-md-table mp-logs-table">
          <table>
            <thead>
              <tr>
                <th>{words.columns.time}</th>
                <th>{words.columns.level}</th>
                <th>{words.columns.area}</th>
                <th>{words.columns.message}</th>
              </tr>
            </thead>
            <tbody>
              {shown.map((e) => (
                <tr key={e.id} className={`mp-logs-row--${e.level}`}>
                  <td className="mp-logs-time">{time(e.t)}</td>
                  <td>
                    <span className={`mp-logs-level mp-logs-level--${e.level}`}>{e.level}</span>
                  </td>
                  <td>{e.area}</td>
                  <td className="mp-logs-message">{e.message}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : (
        <EmptyState size="sm">{words.empty}</EmptyState>
      )}
    </div>
  );
}

const perSecond = (s: SpanEntry) => (s.items != null && s.ms > 0 ? Math.round((s.items / s.ms) * 10000) / 10 : null);

function Timings({ spans, version }: { spans: readonly SpanEntry[]; version: number }) {
  const shown = useMemo(() => spans.slice(-SHOWN).reverse(), [spans, version]); // eslint-disable-line react-hooks/exhaustive-deps
  if (!shown.length) return <EmptyState size="sm">{words.noSpans}</EmptyState>;
  return (
    <div className="mp-md-table mp-logs-table">
      <table>
        <thead>
          <tr>
            <th>{words.columns.time}</th>
            <th>{words.columns.area}</th>
            <th>{words.columns.operation}</th>
            <th className="mp-md-right">{words.columns.ms}</th>
            <th className="mp-md-right">{words.columns.items}</th>
            <th className="mp-md-right">{words.columns.perSecond}</th>
          </tr>
        </thead>
        <tbody>
          {shown.map((s) => (
            <tr key={s.id}>
              <td className="mp-logs-time">{time(s.t)}</td>
              <td>{s.area}</td>
              <td>{s.name}</td>
              <td className="mp-md-right">{s.ms}</td>
              <td className="mp-md-right">{s.items ?? ''}</td>
              <td className="mp-md-right">{perSecond(s) ?? ''}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function StatsTable({ rows }: { rows: readonly Stat[] }) {
  return (
    <div className="mp-md-table mp-logs-table">
      <table>
        <thead>
          <tr>
            <th>{words.columns.area}</th>
            <th>{words.columns.operation}</th>
            {(['count', 'median', 'p95', 'max', 'total', 'items', 'perSecond'] as const).map((k) => (
              <th key={k} className="mp-md-right">
                {words.columns[k]}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((r) => (
            <tr key={r.key}>
              <td>{r.area}</td>
              <td>{r.name}</td>
              <td className="mp-md-right">{r.count}</td>
              <td className="mp-md-right">{r.median}</td>
              <td className="mp-md-right">{r.p95}</td>
              <td className="mp-md-right">{r.max}</td>
              <td className="mp-md-right">{r.total}</td>
              <td className="mp-md-right">{r.items ?? ''}</td>
              <td className="mp-md-right">{r.perSecond ?? ''}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

const defaultRunName = () => `run-${new Date().toISOString().slice(0, 16).replace(/[T:]/g, '-')}`;

function Statistics({ spans, version, onNote }: { spans: readonly SpanEntry[]; version: number; onNote: (n: string) => void }) {
  const [by, setBy] = useState<SortKey>('p95');
  const [name, setName] = useState(defaultRunName);
  const rows = useMemo(() => sortStats(stats(spans), by), [spans, by, version]); // eslint-disable-line react-hooks/exhaustive-deps

  const save = () => {
    call<string>('dev_runs_save', { name, run: { date: new Date().toISOString(), spans: spans.length, stats: stats(spans) } }).then(
      (file) => {
        onNote(words.saved(file));
        setName(defaultRunName());
      },
      (e) => onNote(words.saveFailed(String(e))),
    );
  };

  return (
    <div className="mp-logs">
      <div className="mp-logs-filters">
        <Select value={by} onChange={(v) => setBy(v as SortKey)} options={Object.keys(words.sorts).map((value) => ({ value, label: words.sorts[value] }))} className="mp-logs-select" ariaLabel={words.sortLabel} />
        <div className="mp-toolbar-end">
          <TextInput value={name} onChange={(e) => setName(e.target.value)} aria-label={words.saveName} className="mp-logs-name" />
          <Button variant="primary" onClick={save} disabled={!canRead() || !rows.length || !name.trim()}>
            {words.save}
          </Button>
        </div>
      </div>
      {rows.length ? <StatsTable rows={rows} /> : <EmptyState size="sm">{words.noSpans}</EmptyState>}
    </div>
  );
}

interface SavedRun {
  date?: string;
  stats?: Stat[];
  build?: { version?: string; commit?: string | null; branch?: string | null };
}

const CURRENT = '';

function Compare({ spans, version }: { spans: readonly SpanEntry[]; version: number }) {
  const [runs, setRuns] = useState<{ name: string }[] | null>(null);
  const [a, setA] = useState<string | null>(null);
  const [b, setB] = useState<string>(CURRENT);
  const [loaded, setLoaded] = useState<Record<string, SavedRun>>({});

  useEffect(() => {
    if (!canRead()) return setRuns([]);
    void call<{ name: string }[]>('dev_runs_list').then(
      (list) => {
        setRuns(list);
        setA((was) => was ?? list[0]?.name ?? null);
      },
      () => setRuns([]),
    );
  }, []);

  useEffect(() => {
    for (const name of [a, b]) {
      if (!name || loaded[name]) continue;
      void call<SavedRun | null>('dev_runs_read', { name }).then((run) => run && setLoaded((l) => ({ ...l, [name]: run })));
    }
  }, [a, b, loaded]);

  const current = useMemo(() => stats(spans), [spans, version]); // eslint-disable-line react-hooks/exhaustive-deps
  const statsOf = (name: string | null) => (name === CURRENT ? current : name ? (loaded[name]?.stats ?? []) : []);
  const rows = useMemo(() => compare(statsOf(a), statsOf(b)), [a, b, loaded, current]); // eslint-disable-line react-hooks/exhaustive-deps

  if (runs && !runs.length) return <EmptyState size="sm">{words.noRuns}</EmptyState>;
  const options = [{ value: CURRENT, label: words.current }, ...(runs ?? []).map((r) => ({ value: r.name, label: r.name }))];
  const facts = (name: string | null) => {
    const run = name ? loaded[name] : undefined;
    return run ? words.runFacts(run.build?.version ?? '', run.build?.commit ?? '', run.date?.slice(0, 16).replace('T', ' ') ?? '') : '';
  };
  const change = (n: number | null) => (n == null ? '' : `${n > 0 ? '+' : ''}${n}%`);
  const changeClass = (n: number | null) => (n == null ? '' : n > 10 ? 'mp-logs-worse' : n < -10 ? 'mp-logs-better' : '');

  return (
    <div className="mp-logs">
      <div className="mp-logs-filters">
        <Select value={a ?? CURRENT} onChange={setA} options={options} className="mp-logs-select" ariaLabel={words.runA} />
        <span className="mp-status-muted">{facts(a)}</span>
        <Select value={b} onChange={setB} options={options} className="mp-logs-select" ariaLabel={words.runB} />
        <span className="mp-status-muted">{facts(b)}</span>
      </div>
      <div className="mp-md-table mp-logs-table">
        <table>
          <thead>
            <tr>
              <th>{words.columns.operation}</th>
              <th className="mp-md-right">{words.columns.count}</th>
              <th className="mp-md-right">{words.columns.median}</th>
              <th className="mp-md-right">{words.columns.change}</th>
              <th className="mp-md-right">{words.columns.p95}</th>
              <th className="mp-md-right">{words.columns.change}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={r.key}>
                <td>{r.key}</td>
                <td className="mp-md-right">{`${r.a?.count ?? '–'} → ${r.b?.count ?? '–'}`}</td>
                <td className="mp-md-right">{`${r.a?.median ?? '–'} → ${r.b?.median ?? '–'}`}</td>
                <td className={`mp-md-right ${changeClass(r.medianChange)}`}>{change(r.medianChange)}</td>
                <td className="mp-md-right">{`${r.a?.p95 ?? '–'} → ${r.b?.p95 ?? '–'}`}</td>
                <td className={`mp-md-right ${changeClass(r.p95Change)}`}>{change(r.p95Change)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
