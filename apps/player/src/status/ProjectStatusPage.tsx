/**
 * "Project status", a page of the test build only (shell/pages.tsx): the project's own notes, read live from the
 * notes folder on disk (src-tauri/src/dev_docs.rs). Four views: the status board, the roadmap, the timeline (a Gantt
 * chart of the rounds) and the notes themselves, with a search across all of them.
 */
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type MouseEvent } from 'react';
import {
  BrowseLayout, Card, CardHeader, Chip, EmptyState, IconButton, IconChevronDown, IconChevronUp, IconFileText, IconRefresh, ListRow, SearchField,
  SegmentedControl, Spinner, formatBytes,
} from '@pastel-studio/react';
import { canRead, countMatches, groupDocs, linkedDoc, listDocs, readDoc, readStatus, snippet, type DocList, type Status } from './data';
import { dateOf, schedule, today } from './gantt';
import { renderMarkdown } from './markdown';
import { statusStrings as words } from './statusStrings';
import './status.css';

type View = 'board' | 'road' | 'gantt' | 'docs';
const VIEWS: { value: View; label: string }[] = (['board', 'road', 'gantt', 'docs'] as const).map((value) => ({ value, label: words.views[value] }));

interface Loaded {
  status: Status | null;
  docs: DocList | null;
  error: string | null;
}

export default function ProjectStatusPage() {
  const [view, setView] = useState<View>('board');
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  // Bumped by Refresh: the open note and the search read again too.
  const [round, setRound] = useState(0);

  const load = useCallback(async () => {
    if (!canRead()) {
      setLoaded({ status: null, docs: null, error: null });
      return;
    }
    try {
      const [status, docs] = await Promise.all([readStatus(), listDocs()]);
      setLoaded({ status, docs, error: null });
    } catch (e) {
      setLoaded({ status: null, docs: null, error: String(e) });
    }
  }, []);

  const refresh = useCallback(() => {
    setRound((r) => r + 1);
    void load();
  }, [load]);

  useEffect(() => {
    void load();
  }, [load]);

  const toolbar = (
    <div className="mp-toolbar-line">
      <SegmentedControl options={VIEWS} value={view} onChange={setView} ariaLabel={words.viewsLabel} />
      <div className="mp-toolbar-end">
        {loaded?.status?.updated ? <span className="mp-status-muted">{words.updated(loaded.status.updated)}</span> : undefined}
        <IconButton label={words.refresh} onClick={refresh}>
          <IconRefresh />
        </IconButton>
      </div>
    </div>
  );

  let content;
  if (!loaded) content = <EmptyState icon={<Spinner />}>{words.loading}</EmptyState>;
  else if (!canRead()) content = <EmptyState>{words.browserOnly}</EmptyState>;
  else if (loaded.error) content = <EmptyState>{words.failed(loaded.error)}</EmptyState>;
  else if (loaded.docs && !loaded.docs.found) content = <EmptyState title={words.noFolderTitle}>{words.noFolder(loaded.docs.folder)}</EmptyState>;
  else if (view === 'docs') content = <DocsView docs={loaded.docs!} round={round} />;
  else if (!loaded.status) content = <EmptyState title={words.noStatusTitle}>{words.noStatus(loaded.docs?.folder ?? '')}</EmptyState>;
  else if (view === 'board') content = <Board status={loaded.status} />;
  else if (view === 'road') content = <Road status={loaded.status} />;
  else content = <Gantt status={loaded.status} />;

  return (
    <BrowseLayout label={words.views[view]} toolbar={toolbar} padding={view === 'docs' ? 'none' : 'md'} scroll="inside">
      {content}
    </BrowseLayout>
  );
}

/** The class of a tone or a state: merged, review, open, done, plan. */
const toneClass = (tone: string) => `mp-status-tone mp-status-tone--${/^[a-z]+$/.test(tone) ? tone : 'open'}`;

function Board({ status }: { status: Status }) {
  return (
    <div className="mp-status-board">
      {status.headline ? <h2 className="mp-status-headline">{status.headline}</h2> : undefined}
      {status.lede ? <p className="mp-status-lede">{status.lede}</p> : undefined}
      {status.chips?.length ? (
        <div className="mp-status-chips" aria-label={words.board.chips}>
          {status.chips.map(([label, value]) => (
            <Card key={label} padding="sm" className="mp-status-chip">
              <span className="mp-status-muted">{label}</span>
              <strong>{value}</strong>
            </Card>
          ))}
        </div>
      ) : undefined}
      <div className="mp-status-columns">
        {status.state?.length ? (
          <Card as="section" className="mp-status-card">
            <CardHeader title={words.board.state} />
            <ul className="mp-status-list">
              {status.state.map(([tone, text], n) => (
                <li key={n}>
                  <span className={toneClass(tone)}>{words.board.tones[tone] ?? tone}</span>
                  <span>{text}</span>
                </li>
              ))}
            </ul>
          </Card>
        ) : undefined}
        <div className="mp-status-stack">
          {status.next?.length ? (
            <Card as="section" className="mp-status-card">
              <CardHeader title={words.board.next} />
              <ol className="mp-status-numbered">
                {status.next.map((t, n) => <li key={n}>{t}</li>)}
              </ol>
            </Card>
          ) : undefined}
          {status.you?.length ? (
            <Card as="section" className="mp-status-card">
              <CardHeader title={words.board.you} />
              <ul className="mp-status-bullets">
                {status.you.map((t, n) => <li key={n}>{t}</li>)}
              </ul>
            </Card>
          ) : undefined}
        </div>
      </div>
      {status.prs?.length ? (
        <Card as="section" className="mp-status-card">
          <CardHeader title={words.board.prs} />
          <div className="mp-md-table">
            <table>
              <thead>
                <tr>
                  {(['repo', 'number', 'title', 'state', 'note'] as const).map((k) => <th key={k}>{words.board.prColumns[k]}</th>)}
                </tr>
              </thead>
              <tbody>
                {status.prs.map(([repo, number, title, state, note]) => (
                  <tr key={`${repo}${number}`}>
                    <td>{repo}</td>
                    <td>{number}</td>
                    <td>{title}</td>
                    <td>
                      <span className={toneClass(state)}>{words.board.tones[state] ?? state}</span>
                    </td>
                    <td>{note}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      ) : undefined}
    </div>
  );
}

function Road({ status }: { status: Status }) {
  return (
    <div className="mp-status-road">
      {(['now', 'next', 'later'] as const).map((key) => (
        <Card as="section" key={key} className={`mp-status-card mp-status-road--${key}`}>
          <CardHeader title={words.road[key]} />
          <ul className="mp-status-bullets">
            {(status.road?.[key] ?? []).map((t, n) => <li key={n}>{t}</li>)}
          </ul>
        </Card>
      ))}
    </div>
  );
}

/** A lane's colour name (`--lilac`) as a class; status.css maps the names it knows to the theme's roles. */
const laneClass = (c: string | undefined) => {
  const name = (c ?? '').replace(/^-+/, '');
  return `mp-gantt-bar mp-gantt-c--${/^[a-z]+$/.test(name) ? name : 'none'}`;
};

const shortDate = (day: number) => new Date(`${dateOf(day)}T00:00:00Z`).toLocaleDateString(undefined, { month: 'short', day: 'numeric', timeZone: 'UTC' });

function Gantt({ status }: { status: Status }) {
  const now = today();
  const { bars, first, last } = useMemo(() => schedule(status, now), [status, now]);
  const lanes = status.lanes ?? [];
  if (!lanes.length || !bars.length) return <EmptyState>{words.gantt.empty}</EmptyState>;
  const span = last - first + 1;
  const at = (day: number) => `${((day - first) / span) * 100}%`;
  const width = (from: number, to: number) => `${((to - from + 1) / span) * 100}%`;
  // A date on the scale every week, or every day on a short plan.
  const step = span > 21 ? 7 : 1;
  const ticks = Array.from({ length: Math.ceil(span / step) }, (_, n) => first + n * step);
  return (
    <div className="mp-gantt" aria-label={words.gantt.label}>
      <div className="mp-gantt-grid">
        <div className="mp-gantt-scale-head" />
        <div className="mp-gantt-scale">
          {ticks.map((d) => (
            <span key={d} className="mp-gantt-tick" style={{ left: at(d) }}>
              {shortDate(d)}
            </span>
          ))}
        </div>
        {lanes.map((lane) => {
          const mine = bars.filter((b) => b.task.lane === lane.id);
          return (
            <div key={lane.id} className="mp-gantt-row">
              <div className="mp-gantt-lane">{lane.name}</div>
              <div className="mp-gantt-track">
                {ticks.map((d) => <span key={d} className="mp-gantt-line" style={{ left: at(d) }} />)}
                {mine.map((b) => {
                  const state = words.gantt.states[b.task.state] ?? b.task.state;
                  const tip = words.gantt.bar(b.task.name, state, dateOf(b.start), dateOf(b.end)) + (b.task.note ? ` (${b.task.note})` : '');
                  return (
                    <div
                      key={b.task.id}
                      className={`${laneClass(lane.c)} mp-gantt-bar--${/^[a-z]+$/.test(b.task.state) ? b.task.state : 'plan'}`}
                      style={{ left: at(b.start), width: width(b.start, b.end) }}
                      title={tip}
                      aria-label={tip}
                    >
                      <span>{b.task.name}</span>
                    </div>
                  );
                })}
                <span className="mp-gantt-today" style={{ left: at(now) }} />
              </div>
            </div>
          );
        })}
        <div className="mp-gantt-scale-head" />
        <div className="mp-gantt-scale">
          <span className="mp-gantt-today-label" style={{ left: at(now) }}>
            {words.gantt.today}
          </span>
        </div>
      </div>
      <div className="mp-gantt-key">
        {(['done', 'review', 'plan'] as const).map((s) => (
          <Chip key={s}>
            <span className={`mp-gantt-swatch mp-gantt-bar--${s}`} />
            {words.gantt.states[s]}
          </Chip>
        ))}
      </div>
      {status.gnote ? <p className="mp-status-muted mp-gantt-note">{status.gnote}</p> : undefined}
    </div>
  );
}

const when = (seconds: number) => new Date(seconds * 1000).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });

function DocsView({ docs, round }: { docs: DocList; round: number }) {
  const [open, setOpen] = useState<string | null>(() => docs.docs.find((d) => /next-session\.md$/.test(d.name))?.name ?? docs.docs[0]?.name ?? null);
  const [query, setQuery] = useState('');
  // Every note's text, for the search; read once, again after Refresh.
  const [texts, setTexts] = useState<Map<string, string> | null>(null);
  const groups = useMemo(() => groupDocs(docs, words.docs.groups), [docs]);
  const searching = query.trim().length >= 2;

  useEffect(() => setTexts(null), [round]);
  useEffect(() => {
    if (!searching || texts) return;
    let live = true;
    void Promise.all(docs.docs.map(async (d) => [d.name, (await readDoc(d.name).catch(() => null)) ?? ''] as const)).then((all) => {
      if (live) setTexts(new Map(all));
    });
    return () => {
      live = false;
    };
  }, [searching, texts, docs]);

  const results = useMemo(() => {
    if (!searching || !texts) return [];
    return docs.docs
      .map((d) => ({ doc: d, count: countMatches(texts.get(d.name) ?? '', query), line: snippet(texts.get(d.name) ?? '', query) }))
      .filter((r) => r.count > 0)
      .sort((a, b) => b.count - a.count);
  }, [searching, texts, docs, query]);

  const row = (name: string, title: string, description: string) => (
    <ListRow
      key={name}
      icon={<IconFileText />}
      title={title}
      description={description}
      aria-current={name === open ? 'true' : undefined}
      className={name === open ? 'mp-docs-row mp-docs-row--open' : 'mp-docs-row'}
      onClick={() => setOpen(name)}
    />
  );

  return (
    <div className="mp-docs">
      <nav className="mp-docs-index" aria-label={words.docs.index}>
        <SearchField value={query} onChange={setQuery} placeholder={words.docs.search} className="mp-docs-search" />
        <div className="mp-docs-list">
          {searching ? (
            !texts ? (
              <EmptyState size="sm" icon={<Spinner />}>{words.loading}</EmptyState>
            ) : results.length ? (
              results.map((r) => row(r.doc.name, r.doc.title, `${words.docs.matches(r.count)} · ${r.line}`))
            ) : (
              <EmptyState size="sm">{words.docs.noMatches}</EmptyState>
            )
          ) : (
            groups.map((g) => (
              <section key={g.name} className="mp-docs-group">
                <h3 className="mp-docs-group-name">{g.name}</h3>
                {g.docs.map((d) => row(d.name, d.title, words.docs.modified(when(d.modified), formatBytes(d.size))))}
              </section>
            ))
          )}
        </div>
      </nav>
      <div className="mp-docs-reader">{open ? <Reader name={open} query={searching ? query.trim() : ''} round={round} onOpen={setOpen} /> : <EmptyState>{words.docs.pick}</EmptyState>}</div>
    </div>
  );
}

/** Wraps every match of `query` in the text under `root` in a `<mark>`; returns the marks. */
function highlight(root: HTMLElement, query: string): HTMLElement[] {
  if (!query) return [];
  const q = query.toLowerCase();
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  for (let n = walker.nextNode(); n; n = walker.nextNode()) if ((n as Text).data.toLowerCase().includes(q)) nodes.push(n as Text);
  const marks: HTMLElement[] = [];
  for (const node of nodes) {
    let rest: Text = node;
    for (let at = rest.data.toLowerCase().indexOf(q); at !== -1; at = rest.data.toLowerCase().indexOf(q)) {
      const hit = rest.splitText(at);
      rest = hit.splitText(q.length);
      const mark = document.createElement('mark');
      mark.className = 'mp-md-hit';
      hit.replaceWith(mark);
      mark.appendChild(hit);
      marks.push(mark);
    }
  }
  return marks;
}

/** Scrolls the note so `mark` is in the middle of it; only the note moves, not the page around it. */
function centre(mark: HTMLElement) {
  const reader = mark.closest<HTMLElement>('.mp-docs-reader');
  if (!reader) return;
  const box = reader.getBoundingClientRect();
  reader.scrollTop += mark.getBoundingClientRect().top - box.top - box.height / 2;
}

function Reader({ name, query, round, onOpen }: { name: string; query: string; round: number; onOpen: (name: string) => void }) {
  const [text, setText] = useState<string | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [hits, setHits] = useState<HTMLElement[]>([]);
  const [current, setCurrent] = useState(0);
  const body = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let live = true;
    setError(null);
    readDoc(name).then(
      (t) => live && setText(t),
      (e) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
  }, [name, round]);

  const html = useMemo(() => (text ? renderMarkdown(text) : ''), [text]);

  // The hits, marked in the note once it is on the page; the first is scrolled to.
  useLayoutEffect(() => {
    const root = body.current;
    if (!root) return;
    // Put afresh, so the marks of an earlier search are gone.
    root.innerHTML = html;
    const marks = highlight(root, query);
    setHits(marks);
    setCurrent(0);
    if (marks[0]) centre(marks[0]);
  }, [html, query]);

  useEffect(() => {
    hits.forEach((m, n) => m.classList.toggle('mp-md-hit--current', n === current));
  }, [hits, current]);

  const go = (step: number) => {
    if (!hits.length) return;
    const to = (current + step + hits.length) % hits.length;
    setCurrent(to);
    centre(hits[to]!);
  };

  // Links: another note opens here, an anchor scrolls; nothing leaves the page.
  const onClick = (e: MouseEvent) => {
    const a = (e.target as HTMLElement).closest('a');
    if (!a) return;
    e.preventDefault();
    const href = a.getAttribute('href') ?? '';
    if (href.startsWith('#')) {
      body.current?.querySelector(`[id="${CSS.escape(decodeURIComponent(href.slice(1)))}"]`)?.scrollIntoView({ block: 'start' });
      return;
    }
    const doc = linkedDoc(name, href);
    if (doc) onOpen(doc);
  };

  if (error) return <EmptyState>{words.failed(error)}</EmptyState>;
  if (text === undefined) return <EmptyState icon={<Spinner />}>{words.loading}</EmptyState>;
  if (text === null) return <EmptyState>{words.docs.missing(name)}</EmptyState>;
  return (
    <article className="mp-docs-article">
      <div className="mp-docs-head">
        <span className="mp-status-muted">{name}</span>
        {query ? (
          <div className="mp-docs-hits">
            <span className="mp-status-muted">{hits.length ? words.docs.hit(current + 1, hits.length) : words.docs.matches(0)}</span>
            <IconButton size="sm" label={words.docs.previous} onClick={() => go(-1)} disabled={!hits.length}>
              <IconChevronUp />
            </IconButton>
            <IconButton size="sm" label={words.docs.next} onClick={() => go(1)} disabled={!hits.length}>
              <IconChevronDown />
            </IconButton>
          </div>
        ) : undefined}
      </div>
      {/* Filled by the effect above, from markdown.ts, which escapes every character of the note. */}
      <div ref={body} className="mp-md" onClick={onClick} />
    </article>
  );
}
