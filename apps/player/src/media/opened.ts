/**
 * Files the system hands the app ("Open with", a double-click, a second launch, a drop on the window, the Open
 * dialog). The Rust side (`open.rs`) allows exactly those files for the engine and tells the page; they play at
 * once (D16). Explorer hands a selection over one file at a time: the first plays without waiting for the others,
 * which then join it (Plan 8, Round P). Only the desktop app receives files.
 */
import { useEffect, useRef } from 'react';
import { isDesktop } from '@pastel-studio/desktop';
import { blockedInBigPicture } from '../shell/bigPicture';
import { strings } from '../strings';
import type { LibTrack, LibVideo } from './library';

export type Opened = ({ kind: 'audio' } & LibTrack) | ({ kind: 'video' } & LibVideo);

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

/** Whether the app was started with files: they arrive a moment later, and the page opens on the player. */
export async function launchedWithFiles(): Promise<boolean> {
  if (!isDesktop()) return false;
  return invoke<boolean>('open_launched').catch(() => false);
}

/** The Open dialog; resolves to the files picked (none when cancelled, and in Big Picture, which would cover it). */
export async function pickFiles(): Promise<Opened[]> {
  if (blockedInBigPicture()) return [];
  return invoke<Opened[]>('open_pick', { title: strings.player.dialogTitle, audioLabel: strings.player.audioFiles, videoLabel: strings.player.videoFiles });
}

/**
 * Calls `onFiles` with every batch the system hands the app, including one that came before the page was ready.
 * `joins`: the batch is the rest of a selection whose first file was handed over already; it goes after what plays.
 */
export function useOpenedFiles(onFiles: (items: Opened[], joins: boolean) => void): void {
  const latest = useRef(onFiles);
  latest.current = onFiles;
  useEffect(() => {
    if (!isDesktop()) return;
    let alive = true;
    let off: (() => void) | undefined;
    const take = () =>
      void invoke<{ items: Opened[]; joins: boolean }>('open_take').then(
        (taken) => alive && taken.items.length > 0 && latest.current(taken.items, taken.joins),
        () => {},
      );
    void import('@tauri-apps/api/event')
      .then(({ listen }) => listen('open-files', take))
      .then((unlisten) => {
        if (alive) off = unlisten;
        else unlisten();
        // Anything that arrived before the listener was ready is waiting.
        take();
      });
    return () => {
      alive = false;
      off?.();
    };
  }, []);
}
