/**
 * Choose pictures (the desktop app's `picks.rs`): a title's poster, backdrop and logo, or an episode's picture, picked
 * among TMDB's others, frames of the video, or an image of the person's own. A pick is theirs: nothing found later
 * replaces it, and the automatic picture comes back when they let go of it.
 */
import { blockedInBigPicture } from '../shell/bigPicture';
import { strings } from '../strings';
import type { EditWhat } from './corrections';

/** `cover`: an album's (`albumCovers.ts`). */
export type PictureRole = 'poster' | 'backdrop' | 'logo' | 'still' | 'cover';
export type Tone = 'light' | 'dark' | 'mixed';

/** One of TMDB's pictures of a title. */
export interface Offered {
  path: string;
  /** Two letters; nothing for a picture with no words on it. */
  lang: string | null;
  width: number;
  height: number;
}

/** One picture of a title: what shows now, what would by itself, and what else TMDB has. */
export interface PictureState {
  role: PictureRole;
  /** Pictures of the library's cache (`usePoster`): the one shown now, and the automatic one (the same unless `own`). */
  current: string | null;
  automatic: string | null;
  own: boolean;
  /** Where the person's own came from: "tmdb:/x.jpg", "frame:35", "own". */
  source: string | null;
  /** A logo's: the surface it reads on is the other one. */
  tone: Tone | null;
  automaticTone: Tone | null;
  tmdb: Offered[];
  /** The path of TMDB's that is the automatic picture, when it is one of TMDB's. */
  chosen: string | null;
  /** Frames of the video can be offered. */
  frames: boolean;
  /** The one shown now is a frame the app took from the video by itself, since none was found. */
  made: boolean;
}

/** A picture made to be picked: a frame of the video, or an image of the person's own. */
export interface Made {
  hash: string;
  width: number;
  height: number;
  /** A frame's place in the video, in hundredths. */
  at: number | null;
  tone: Tone | null;
}

export type PickSource = { from: 'automatic' } | { from: 'tmdb'; path: string } | { from: 'made'; hash: string };

async function invoke<T>(cmd: string, args: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

export const picturesGet = (what: EditWhat) => invoke<PictureState[]>('pictures_get', { what });
/** Frames at these moments (hundredths of the video's length, four at most). It takes a moment: an engine reads the file. */
export const pictureFrames = (what: EditWhat, role: PictureRole, moments: number[]) => invoke<Made[]>('picture_frames', { what, role, moments });
/** Windows' dialog for an image of the person's own; nothing when they chose none. */
export const pictureOpen = async (role: PictureRole) =>
  // Not in Big Picture: the dialog would lie under the window.
  blockedInBigPicture() ? null : invoke<Made | null>('picture_open', { role, title: strings.pictures.openTitle, images: strings.pictures.images });
export const picturePick = (what: EditWhat, role: PictureRole, source: PickSource) => invoke<void>('picture_pick', { what, role, source });

/** Why a picture could not be made or kept, in words. */
export function pictureProblem(e: unknown): string {
  const why = String(e);
  return why === 'too-large' ? strings.pictures.tooLarge : why === 'not-a-picture' ? strings.pictures.notPicture : why === 'picture-gone' ? strings.pictures.gone : strings.match.failed(why);
}

/** One of TMDB's pictures, small, to choose by. */
export interface Preview {
  url: string;
  tone: Tone | null;
}

const AT_ONCE = 6;
const previews = new Map<string, Promise<Preview | null>>();
const waiting: (() => void)[] = [];
let running = 0;

/** A few at a time: a title can have two dozen of each. */
export function inTurn<T>(work: () => Promise<T>): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const run = () => {
      running += 1;
      work()
        .then(resolve, reject)
        .finally(() => {
          running -= 1;
          waiting.shift()?.();
        });
    };
    if (running < AT_ONCE) run();
    else waiting.push(run);
  });
}

/** A preview of one of TMDB's pictures, asked for once; nothing when there is none to show. */
export function previewOf(role: PictureRole, path: string): Promise<Preview | null> {
  const key = `${role}:${path}`;
  let known = previews.get(key);
  if (!known) {
    known = inTurn(() => invoke<[string, Tone | null] | null>('picture_preview', { role, path })).then(
      (found) => (found ? { url: found[0], tone: found[1] } : null),
      () => {
        // Asked again the next time it is shown.
        previews.delete(key);
        return null;
      },
    );
    previews.set(key, known);
  }
  return known;
}

/** The moments of each batch of frames: four spread over the video, and other ones each time it is asked. */
export function frameMoments(batch: number): number[] {
  // Each start is another remainder of the step between frames, so eight batches share no moment.
  const starts = [20, 10, 15, 5, 12, 7, 17, 3];
  const from = starts[batch % starts.length] + Math.floor(batch / starts.length);
  return [0, 1, 2, 3].map((i) => Math.min(95, from + i * 20));
}
