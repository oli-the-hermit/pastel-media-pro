import { useEffect, useState } from 'react';
import type { PageKey } from './pages';

/**
 * Whether the bar of the song has a place on a page (ux.md §6, 2026-12-23). Never on the player, which is that song.
 * Streaming is for video: there it shows only for a song that plays. One paused on Streaming keeps its bar until the
 * page is left, so it can be played on from where it was paused. Every other page has it whenever a song is loaded.
 */
export function useSongBar(page: PageKey, playing: boolean): boolean {
  // The page a song was last heard on, while that page is open.
  const [heardOn, setHeardOn] = useState<PageKey | null>(null);
  useEffect(() => setHeardOn((on) => (playing || on === page ? page : null)), [page, playing]);
  if (page === 'player') return false;
  return page !== 'streaming' || playing || heardOn === page;
}
