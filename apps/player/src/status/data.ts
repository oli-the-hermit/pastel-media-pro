/**
 * What the "Project status" page reads: `status.json`, `index.json` and the notes of the project's notes folder,
 * through the debug build's `dev_docs_*` commands (src-tauri/src/dev_docs.rs).
 */
import { isDesktop } from '@pastel-studio/desktop';

export type Pair = [string, string];

export interface Lane {
  id: string;
  name: string;
  /** A colour's name, as `--lilac`: mapped to the theme's roles in status.css. */
  c?: string;
}

export interface Task {
  id: string;
  lane: string;
  name: string;
  /** `done`, `review` or `plan`. */
  state: string;
  /** Done and in-review tasks: their first and last day, `YYYY-MM-DD`. */
  from?: string;
  to?: string;
  /** Planned tasks: how many days, and after which tasks (else from `start`). */
  days?: number;
  after?: string[];
  start?: string;
  note?: string;
}

export interface Status {
  updated?: string;
  headline?: string;
  lede?: string;
  chips?: Pair[];
  start?: string;
  lanes?: Lane[];
  tasks?: Task[];
  gnote?: string;
  /** `[tone, text]`: merged, review, open. */
  state?: Pair[];
  next?: string[];
  you?: string[];
  /** `[repo, number, title, state, note]`. */
  prs?: [string, string, string, string, string][];
  road?: { now?: string[]; next?: string[]; later?: string[] };
}

export interface DocEntry {
  name: string;
  title: string;
  modified: number;
  size: number;
}

export interface DocList {
  folder: string;
  found: boolean;
  docs: DocEntry[];
  index?: unknown;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

/** Whether the notes can be read here (the desktop build, or a page on the bridge). */
export const canRead = (): boolean => isDesktop();

export const readStatus = () => call<Status | null>('dev_docs_status');
export const listDocs = () => call<DocList>('dev_docs_list');
export const readDoc = (name: string) => call<string | null>('dev_docs_read', { name });

export interface DocGroup {
  name: string;
  docs: DocEntry[];
}

interface IndexGroup {
  name?: string;
  title?: string;
  docs?: (string | { name?: string; file?: string })[];
}

/**
 * The notes in groups. With an `index.json` of `{ groups: [{ name, docs: ["a.md", …] }] }`, its groups, in its
 * order, and the notes it doesn't name under "Other"; without one, the notes at the top, each subfolder, then the
 * archives.
 */
export function groupDocs(list: DocList, words: { top: string; archives: string; other: string }): DocGroup[] {
  const index = list.index as { groups?: IndexGroup[] } | undefined;
  const byName = new Map(list.docs.map((d) => [d.name, d]));
  if (index && Array.isArray(index.groups)) {
    const placed = new Set<string>();
    const groups: DocGroup[] = [];
    for (const g of index.groups) {
      const docs = (g.docs ?? [])
        .map((d) => (typeof d === 'string' ? d : (d.name ?? d.file ?? '')))
        .map((n) => byName.get(n))
        .filter((d): d is DocEntry => !!d);
      docs.forEach((d) => placed.add(d.name));
      if (docs.length) groups.push({ name: String(g.name ?? g.title ?? ''), docs });
    }
    const rest = list.docs.filter((d) => !placed.has(d.name));
    if (rest.length) groups.push({ name: words.other, docs: rest });
    return groups;
  }
  const top: DocEntry[] = [];
  const archives: DocEntry[] = [];
  const folders = new Map<string, DocEntry[]>();
  for (const d of list.docs) {
    const slash = d.name.indexOf('/');
    if (slash > 0) {
      const folder = d.name.slice(0, slash);
      folders.set(folder, [...(folders.get(folder) ?? []), d]);
    } else if (/archive/i.test(d.name)) archives.push(d);
    else top.push(d);
  }
  const groups: DocGroup[] = [];
  if (top.length) groups.push({ name: words.top, docs: top });
  for (const [name, docs] of [...folders].sort(([a], [b]) => b.localeCompare(a))) groups.push({ name, docs: docs.sort((a, b) => a.name.localeCompare(b.name)) });
  if (archives.length) groups.push({ name: words.archives, docs: archives });
  return groups;
}

/** How many times `query` is in `text`, ignoring case. */
export function countMatches(text: string, query: string): number {
  const q = query.trim().toLowerCase();
  if (!q) return 0;
  const t = text.toLowerCase();
  let count = 0;
  for (let at = t.indexOf(q); at !== -1; at = t.indexOf(q, at + q.length)) count++;
  return count;
}

/** A line of `text` around the first match, for the search's list. */
export function snippet(text: string, query: string, room = 60): string {
  const at = text.toLowerCase().indexOf(query.trim().toLowerCase());
  if (at < 0) return '';
  const from = Math.max(0, at - room);
  const to = Math.min(text.length, at + query.length + room);
  return `${from > 0 ? '…' : ''}${text.slice(from, to).replace(/\s+/g, ' ').trim()}${to < text.length ? '…' : ''}`;
}

/** The note a link in `from` points to, when it is a note: `../plan.md#x` from `a/b.md` → `plan.md`. */
export function linkedDoc(from: string, href: string): string | null {
  if (/^[a-z][\w+.-]*:/i.test(href) || href.startsWith('#') || href.startsWith('/')) return null;
  const path = decodeURIComponent(href.split('#')[0]!.split('?')[0]!);
  if (!/\.md$/i.test(path)) return null;
  const parts = from.split('/').slice(0, -1);
  for (const part of path.split('/')) {
    if (part === '..') {
      if (!parts.length) return null;
      parts.pop();
    } else if (part && part !== '.') parts.push(part);
  }
  return parts.join('/');
}
