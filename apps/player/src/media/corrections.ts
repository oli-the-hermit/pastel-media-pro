/**
 * What the person says a file is (the desktop app's `corrections.rs`), and what is in it (`details.rs`). Nothing here
 * touches a file: the library remembers it, and a rescan never undoes it.
 */

import { blockedInBigPicture } from '../shell/bigPicture';

/** What a file can be marked as. */
export type MarkKind = 'movie' | 'episode' | 'clip';

export interface MarkedFile {
  path: string;
  season: number | null;
  episode: number | null;
}

export interface Mark {
  kind: MarkKind;
  /** A film's or a clip's own name, or the series' name. */
  title: string | null;
  year: number | null;
  /** The key of the series it joins, when there is one already; otherwise the title makes it. */
  series: string | null;
}

export interface Stream {
  kind: string;
  codec: string | null;
  language: string | null;
  title: string | null;
  channels: string | null;
  external: boolean;
}

export interface Details {
  fileName: string;
  folder: string;
  size: number;
  /** Seconds since 1970. */
  changedAt: number;
  addedAt: number;
  container: string | null;
  duration: number | null;
  width: number | null;
  height: number | null;
  fps: number | null;
  hdr: string | null;
  chapters: number;
  streams: Stream[];
}

async function invoke<T>(cmd: string, args: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

/** Says what files are; the key of the series they joined, for episodes. */
export const markVideos = (files: MarkedFile[], what: Mark) => invoke<string | null>('video_mark', { files, what });
/** The file is again what its name says. */
export const unmarkVideo = (path: string) => invoke<void>('video_unmark', { path });
/** The file is not a copy of the film it is shown with. */
export const standAlone = (path: string) => invoke<void>('video_stand_alone', { path });
/** Files that are not versions of the title they are in get one of their own: together, or each alone. */
export const splitFiles = (paths: string[], together: boolean, name: string) => invoke<void>('files_split', { paths, together, name: name.trim() || null, year: null });
/** Files leave the title they are in and become versions of the film `host` is the files of: one step. */
export const moveFiles = (paths: string[], host: string[]) => invoke<void>('files_move', { paths, host });
/** Copies of an episode are listed as episodes of their own; or, with `apart` false, with its other copies again. */
export const episodeApart = (paths: string[], apart: boolean) => invoke<void>('episode_apart', { paths, apart });
/** Remove from the library: the files are forgotten, never deleted. How many were in it. */
export const removeFiles = (paths: string[]) => invoke<number>('file_remove', { paths });
/** Removed files are in the library again, as they were. */
export const restoreFiles = (paths: string[]) => invoke<number>('file_restore', { paths });
/** A file that was removed from the library (it is still on the disk, unless `missing`). */
export interface Removed {
  path: string;
  fileName: string;
  kind: 'video' | 'audio';
  /** Seconds since 1970. */
  removedAt: number;
  missing: boolean;
}
export const removedFiles = () => invoke<Removed[]>('removed_list', {});
/** Another title's files are versions of this one. */
export const joinFiles = (host: string[], paths: string[]) => invoke<void>('files_join', { host, paths });
/** Files are the parts of one copy of a film, in this order; or, with `parts` false, no parts, whatever their names say. */
export const partFiles = (paths: string[], parts: boolean) => invoke<void>('files_parts', { paths, parts });
/** What a version is called; nothing for what its file says. */
export const labelVersion = (path: string, text: string) => invoke<void>('version_label', { path, text: text.trim() || null });
/** The kind of clip these files are (which makes them clips); nothing lets the app say again. */
export const setClipKind = (paths: string[], kind: 'music' | 'web' | 'home' | 'short' | null) => invoke<void>('clip_kind_set', { paths, kind });
/** A file is an extra of the film `of` (by any of that film's files); with none, it is no extra, whatever its name says. */
export const setExtra = (path: string, of: string | null) => invoke<void>('extra_set', { path, of });
/** Opens the page a downloaded video came from, in the computer's own browser: the app looks its address up itself. */
export const openClipPage = async (path: string) => {
  // Not in Big Picture: the browser would open under the window.
  if (!blockedInBigPicture()) await invoke<void>('clip_page_open', { path });
};
/** Shows a video's file in its folder, in the computer's own file manager: only a file of the library. */
export const openClipFolder = async (path: string) => {
  // Not in Big Picture: the folder would open under the window.
  if (!blockedInBigPicture()) await invoke<void>('clip_folder_open', { path });
};
/** The app says again whether a file is an extra. */
export const forgetExtra = (path: string) => invoke<void>('extra_forget', { path });
/** A title to edit: a film or an episode by its file's path, a series by its key. */
export interface EditWhat {
  kind: 'movie' | 'show' | 'episode';
  key: string;
}

/** One field in Edit details: what it holds, what it would hold by itself, and whether it is the person's own. */
export interface EditField {
  value: string;
  automatic: string;
  own: boolean;
}

export interface EditState {
  /** By field: title, original_title, year, tagline, overview, certification; an episode's episode_name, episode_overview; Music's (`MusicEditDialog.tsx`). */
  fields: Record<string, EditField>;
  /** A film's or a series' categories, with every one that can be chosen; an episode has none of its own. */
  categories: { value: string[]; automatic: string[]; own: boolean; choices: string[] } | null;
}

/** One field to write: its words, the categories' keys, or nothing for "Use automatic". */
export interface EditChange {
  field: string;
  value: string | string[] | null;
}

/** What Edit details shows of a title. */
export const editGet = (what: EditWhat) => invoke<EditState>('edit_get', { what });
/** Saves the fields that changed. What a person writes is kept: nothing found online replaces it. */
export const editSave = (what: EditWhat, changes: EditChange[]) => invoke<void>('edit_save', { what, changes });
/** What Edit details is of in Music: an album or a song by its id, an artist by their name. */
export interface MusicEditWhat {
  kind: 'album' | 'song' | 'artist';
  key: string;
}
export const musicEditGet = (what: MusicEditWhat) => invoke<EditState>('music_edit_get', { what });
export const musicEditSave = (what: MusicEditWhat, changes: EditChange[]) => invoke<void>('music_edit_save', { what, changes });
export const videoDetails = (path: string) => invoke<Details>('video_details', { path });

/** The folder a path is in. */
export const folderOf = (path: string) => path.replace(/[\\/][^\\/]*$/, '');

/** Words of a release name whose numbers are not an episode's. */
const NOT_A_NUMBER = /\[[^\]]*\]|\([^)]*\)|\b\d{3,4}[pi]\b|\b(?:x|h\.?)26[45]\b|\b(?:19|20)\d{2}\b|\d\.\d|\b(?:ac|mp|hi)\d+p?\b|\b\d{1,2}bit\b|\b\d+(?:mm|k|fps)\b/gi;

/** The season and episode a file's name seems to give: "S01E05", "1x05", or the last number in it. */
export function guessNumbers(fileName: string): { season: number | null; episode: number | null } {
  const stem = fileName.replace(/\.[^.]+$/, '');
  const both = /\bS(\d{1,2})[ ._-]?E(\d{1,3})/i.exec(stem) ?? /\b(\d{1,2})x(\d{2,3})\b/i.exec(stem);
  if (both) return { season: Number(both[1]), episode: Number(both[2]) };
  const numbers = stem.replace(NOT_A_NUMBER, ' ').match(/\d{1,3}(?!\d)/g);
  return { season: null, episode: numbers ? Number(numbers[numbers.length - 1]) : null };
}
