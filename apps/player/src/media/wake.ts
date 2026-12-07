/**
 * Waking a disk early (Plan 8, Round P): a title's page touches its file when it opens, so a hard disk or USB drive
 * that sleeps is spinning by the time Play is pressed; the player does the same for the file that comes next, near
 * the end of the one that plays. The app does the reading (`wake.rs`), and passes over a file it touched lately.
 */
import { useEffect } from 'react';
import { isDesktop } from '@pastel-studio/desktop';

/** A video is touched for the next one once this little of it is left, in seconds. */
export const WAKE_NEXT_AT = 90;

/** Touches these files. Nothing outside the desktop app, and nothing to wait for. */
export function wakeFiles(paths: (string | null | undefined)[]): void {
  const wanted = paths.filter((p): p is string => !!p);
  if (wanted.length === 0 || !isDesktop()) return;
  void import('@tauri-apps/api/core').then(({ invoke }) => invoke('wake_files', { paths: wanted })).catch(() => {});
}

/** Touches a file while the page that shows it is open: once when it opens, and again when the file changes. */
export function useWake(path: string | null | undefined): void {
  useEffect(() => {
    wakeFiles([path]);
  }, [path]);
}
