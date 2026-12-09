import React from 'react';
import { IconBookmark, IconCaptions, IconMonitor, IconMusic, IconList, IconPlay, IconStats } from '@pastel-studio/react';
import { lastPage, type Settings } from '../settings';
import { strings } from '../strings';
import { statusStrings } from '../status/statusStrings';

/**
 * `status`, the project's own notes (src/status), is a page of the test build only: `VITE_PROJECT_STATUS` is set by
 * `npm run build:status` (tauri.test.conf.json) and the dev server (vite.config.ts), and is empty in every other
 * build, where the page, its words and its code are left out of the bundle.
 */
export type PageKey = keyof typeof strings.pages | 'status' | 'logs';

export interface Page {
  key: PageKey;
  icon: React.ReactNode;
}

/** The pages in the drawer's order (D15). Their names and empty texts are in strings.pages. */
export const PAGES: Page[] = [
  { key: 'player', icon: <IconPlay size={21} /> },
  { key: 'music', icon: <IconMusic size={21} /> },
  { key: 'streaming', icon: <IconMonitor size={21} /> },
  { key: 'playlists', icon: <IconBookmark size={21} /> },
  { key: 'subtitles', icon: <IconCaptions size={21} /> },
  ...(import.meta.env.VITE_PROJECT_STATUS
    ? [
        { key: 'status' as const, icon: <IconStats size={21} /> },
        { key: 'logs' as const, icon: <IconList size={21} /> },
      ]
    : []),
];

/** A page's name in the drawer and the top bar. */
export function pageLabel(key: PageKey): string {
  if (key === 'status') return import.meta.env.VITE_PROJECT_STATUS ? statusStrings.page : '';
  if (key === 'logs') return import.meta.env.VITE_PROJECT_STATUS ? statusStrings.logs.page : '';
  return strings.pages[key].label;
}

/** The pages shown: Streaming only while it's switched on. */
export function visiblePages(settings: Settings): Page[] {
  return PAGES.filter((p) => p.key !== 'streaming' || settings.showStreaming);
}

const isPage = (key: string | null, settings: Settings): key is PageKey => visiblePages(settings).some((p) => p.key === key);

/**
 * The page a launch opens on: the player when the app was started with files (D16), otherwise the "Start on"
 * setting; a page that's hidden, or no remembered page, falls back to the player.
 */
export function startPage(settings: Settings, launchedWithFiles: boolean): PageKey {
  if (launchedWithFiles) return 'player';
  const wanted = settings.startOn === 'last' ? lastPage() : settings.startOn;
  return isPage(wanted, settings) ? wanted : 'player';
}
