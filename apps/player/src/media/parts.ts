/**
 * A film in several files (CD 1, CD 2): one title that plays part by part. What it was watched of, which part it
 * goes on with, and each part as the video that plays. No React here: plain functions, tested on their own.
 */
import { resumePoint, type Play } from './history';
import type { LibPart, LibVideo } from './library';

type History = ReadonlyMap<string, Play>;

/** A film's parts, when it is in several files. */
export const partsOf = (v: Pick<LibVideo, 'parts'>): LibPart[] | null => (v.parts && v.parts.length > 1 ? v.parts : null);

/** One file of a title. */
export interface TitleFile {
  id: string;
  path: string;
  fileName: string;
  missing: boolean;
}

/** Every file of a title: its versions, each with its parts; itself when it is one file. */
export function filesOf(v: LibVideo): TitleFile[] {
  const of = (one: { id: string; path: string; fileName: string; missing?: boolean; parts?: LibPart[] }): TitleFile[] =>
    partsOf(one) ?? [{ id: one.id, path: one.path, fileName: one.fileName, missing: !!one.missing }];
  return v.versions?.length ? v.versions.flatMap(of) : of(v);
}

/** A title is the one a file is of, by the file's id or its path. */
export const hasFile = (v: LibVideo, file: { id?: string; path?: string }) => filesOf(v).some((f) => f.id === file.id || f.path === file.path);

/** The files of the copy that shows: its parts, or itself. What Watched marks, and what a match is for. */
export const copyPaths = (v: LibVideo): string[] => partsOf(v)?.map((p) => p.path) ?? [v.path];

/** One part of a film as the video that plays: the film, with that file's path and length. */
export function asPart(film: LibVideo, index: number): LibVideo {
  const parts = film.parts ?? [];
  const p = parts[index];
  if (!p) return film;
  return { ...film, id: p.id, path: p.path, fileName: p.fileName, duration: p.duration, size: p.size, missing: p.missing, versions: undefined, part: { index, of: parts.length } };
}

/** The part after (or before) the one that plays, that can be played. */
export function nextPart(video: LibVideo, dir: 1 | -1 = 1): LibVideo | null {
  const parts = video.parts ?? [];
  if (!video.part) return null;
  for (let i = video.part.index + dir; i >= 0 && i < parts.length; i += dir) if (!parts[i].missing) return asPart(video, i);
  return null;
}

/**
 * The part a film goes on with: the one played last; once that was seen to its end, the one after it. A part that
 * was hardly started counts only when what comes before it was seen: otherwise the film starts at its first part.
 */
export function currentPart(parts: LibPart[], history: History): number {
  let last = -1;
  parts.forEach((p, i) => {
    const play = history.get(p.path);
    if (play && (last < 0 || play.lastPlayedAt >= (history.get(parts[last].path)?.lastPlayedAt ?? 0))) last = i;
  });
  if (last < 0) return 0;
  const play = history.get(parts[last].path);
  if (play?.finished) return Math.min(last + 1, parts.length - 1);
  if (last > 0 && resumePoint(play) === 0 && !history.get(parts[last - 1].path)?.finished) return 0;
  return last;
}

/**
 * What was watched of a title, as one play: a file's own, or for a film in several files its parts' together, with
 * the whole film's length and the place in it. Finished once its last part is, or every part.
 */
export function playFor(v: LibVideo, history: History): Play | undefined {
  const parts = v.part ? null : partsOf(v);
  if (!parts) return history.get(v.path);
  const plays = parts.map((p) => history.get(p.path));
  if (plays.every((p) => !p)) return undefined;
  const at = currentPart(parts, history);
  const lengths = parts.map((p, i) => p.duration ?? plays[i]?.duration ?? 0);
  const total = lengths.reduce((a, b) => a + b, 0);
  const here = plays[at];
  const finished = plays.every((p) => p?.finished) || (at === parts.length - 1 && !!here?.finished);
  const before = lengths.slice(0, at).reduce((a, b) => a + b, 0);
  return {
    path: v.path,
    position: finished ? total : before + (here && !here.finished ? here.position : 0),
    duration: total,
    finished,
    count: Math.max(...plays.map((p) => p?.count ?? 0)),
    lastPlayedAt: Math.max(...plays.map((p) => p?.lastPlayedAt ?? 0)),
  };
}
