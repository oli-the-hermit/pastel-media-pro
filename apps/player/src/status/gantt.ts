/**
 * The timeline of status.json: done and in-review tasks keep their own days (`from` to `to`); a planned task starts
 * on its `start`, or on the plan's `start`, and never before the day after its `after` tasks end, and lasts `days`.
 */
import type { Status, Task } from './data';

const DAY = 86_400_000;

/** `YYYY-MM-DD` → a day number (days since 1970, in UTC); `null` when it isn't a date. */
export function dayOf(date: string | undefined): number | null {
  if (!date || !/^\d{4}-\d{2}-\d{2}$/.test(date)) return null;
  const t = Date.parse(`${date}T00:00:00Z`);
  return Number.isNaN(t) ? null : Math.round(t / DAY);
}

/** A day number → `YYYY-MM-DD`. */
export function dateOf(day: number): string {
  return new Date(day * DAY).toISOString().slice(0, 10);
}

/** Today's day number, by the local calendar. */
export function today(now = new Date()): number {
  return Math.round(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) / DAY);
}

export interface Bar {
  task: Task;
  /** First and last day, both included. */
  start: number;
  end: number;
}

export interface Schedule {
  bars: Bar[];
  first: number;
  last: number;
}

/** Every task's days. A task in a loop of `after`s, or with nothing to go on, starts on the plan's start. */
export function schedule(status: Status, now = today()): Schedule {
  const tasks = status.tasks ?? [];
  const byId = new Map(tasks.map((t) => [t.id, t]));
  const planStart = dayOf(status.start) ?? now;
  const placed = new Map<string, Bar>();
  const placing = new Set<string>();

  const place = (task: Task): Bar => {
    const known = placed.get(task.id);
    if (known) return known;
    let bar: Bar;
    const from = dayOf(task.from);
    const to = dayOf(task.to);
    if (from != null && task.state !== 'plan') {
      bar = { task, start: from, end: Math.max(from, to ?? from) };
    } else {
      placing.add(task.id);
      let start = dayOf(task.start) ?? from ?? planStart;
      for (const id of task.after ?? []) {
        const before = byId.get(id);
        if (!before || placing.has(id)) continue;
        start = Math.max(start, place(before).end + 1);
      }
      placing.delete(task.id);
      const days = Math.max(1, Math.round(task.days ?? (to != null && from != null ? to - from + 1 : 1)));
      bar = { task, start, end: start + days - 1 };
    }
    placed.set(task.id, bar);
    return bar;
  };

  const bars = tasks.map(place);
  const first = Math.min(now, ...bars.map((b) => b.start));
  const last = Math.max(now, ...bars.map((b) => b.end));
  return { bars, first, last };
}
