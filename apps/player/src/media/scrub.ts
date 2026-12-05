// The small frames over the player's timeline. The desktop app makes them for the video that plays (scrub.rs): a
// frame every few seconds, packed in sheets. Until they are there, and anywhere they can't be, only the time shows.
import { useEffect, useState } from 'react';
import { isDesktop } from '@pastel-studio/desktop';
import { ownAddress } from './library';

/** A video's frames, as `scrub_want` answers: how the sheets are laid out. */
export interface Scrub {
  key: string;
  /** Seconds from one frame to the next. */
  every: number;
  /** A frame's size on a sheet. */
  width: number;
  height: number;
  columns: number;
  rows: number;
  /** How many frames there are in all; the last sheet may not be full. */
  count: number;
  sheets: number;
  /** The frames that are of another moment of the video (it has few key frames there): not shown. */
  far?: number[];
}

/** The frames with each sheet's address. */
export interface ScrubSheets extends Scrub {
  urls: string[];
}

export interface ScrubFrame {
  sheet: number;
  /** Which frame of that sheet, along its rows. */
  index: number;
  /** How many rows that sheet has. */
  rows: number;
}

/**
 * Where the frame of a moment is: the one made at or just before it. Nothing for a video without frames, or for a
 * moment whose frame is of another moment.
 */
export function frameAt(scrub: Scrub, time: number): ScrubFrame | null {
  const per = scrub.columns * scrub.rows;
  if (scrub.count <= 0 || per <= 0 || scrub.every <= 0 || !Number.isFinite(time)) return null;
  const at = Math.min(scrub.count - 1, Math.max(0, Math.floor(time / scrub.every)));
  if (scrub.far?.includes(at)) return null;
  const sheet = Math.floor(at / per);
  const held = Math.min(per, scrub.count - sheet * per);
  return { sheet, index: at % per, rows: Math.ceil(held / scrub.columns) };
}

async function ask(path: string): Promise<ScrubSheets | null> {
  const { invoke } = await import('@tauri-apps/api/core');
  const found = await invoke<Scrub | null>('scrub_want', { path });
  if (!found || found.count <= 0) return null;
  const urls = await Promise.all(Array.from({ length: found.sheets }, (_, n) => ownAddress(`scrub/${found.key}/${n}`)));
  if (urls.some((u) => !u)) return null;
  // Fetched now, so the first frame pointed at shows at once.
  for (const url of urls) new Image().src = url!;
  return { ...found, urls: urls as string[] };
}

/**
 * The frames of the video that plays, once they are there. Asking is what has them made: the app says when they
 * are ready (`scrub://ready`, with the video's path), and they are asked for again.
 */
export function useScrub(path: string | null | undefined): ScrubSheets | null {
  const [held, setHeld] = useState<{ path: string; scrub: ScrubSheets } | null>(null);
  useEffect(() => {
    if (!path || !isDesktop()) return;
    let alive = true;
    let unlisten: (() => void) | undefined;
    const look = () =>
      void ask(path).then(
        (scrub) => alive && scrub && setHeld({ path, scrub }),
        () => {},
      );
    look();
    void import('@tauri-apps/api/event')
      .then(({ listen }) => listen<string>('scrub://ready', (e) => e.payload === path && look()))
      .then(
        (stop) => (alive ? (unlisten = stop) : stop()),
        () => {},
      );
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [path]);
  return held && held.path === path ? held.scrub : null;
}
