/**
 * "Choose a cover…" (the desktop app's `album_covers.rs`): an album's cover, picked among the pictures of its folders,
 * those inside its songs, the one found online, or an image of the person's own. A pick is theirs: it is kept in the
 * app, over the automatic one, which comes back when they let go of it. The album's folder is never written to.
 */
import type { Made, PickSource } from './pictures';
import { inTurn } from './pictures';

/** A picture that is here, by its id, and its file's name; none for one inside a song. */
export interface CoverHere {
  id: string;
  name: string | null;
}

export interface CoverChoices {
  /** Pictures of the library's cache: the one shown now, and the automatic one (the same unless `own`). */
  current: string | null;
  automatic: string | null;
  own: boolean;
  /** Where the person's own came from: "here:<id>", "online", "own". */
  source: string | null;
  here: CoverHere[];
  /** There may be one online. */
  online: boolean;
}

async function invoke<T>(cmd: string, args: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

export const coversGet = (albumId: string) => invoke<CoverChoices>('album_covers_get', { albumId });
/** One of those here, made ready to see and to pick, a few at a time; nothing when the file is no picture after all. */
export const coverHere = (albumId: string, id: string) => inTurn(() => invoke<Made | null>('album_cover_here', { albumId, id })).catch(() => null);
/** The one online, if there is one and it may be asked for ("Look for covers online"). */
export const coverOnline = (albumId: string) => invoke<Made | null>('album_cover_online', { albumId }).catch(() => null);
export const coverPick = (albumId: string, source: PickSource) => invoke<void>('album_cover_pick', { albumId, source });
