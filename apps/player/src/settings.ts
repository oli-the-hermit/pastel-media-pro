/**
 * The app's own settings, kept on this device (`localStorage`, prefix `pastelmedia_`) until profiles bring their
 * database (O16). Read with `useSettings`, which follows changes from any window.
 */
import { useSyncExternalStore } from 'react';
import { ALBUM_SHARES, type AlbumShare } from './media/music';
import { TILE_DEFAULT, tileWidthOf } from './media/tileSize';

/** Where a plain launch opens. A launch with files always opens on the player (D16). */
export type StartPage = 'player' | 'music' | 'streaming' | 'last';

/** How much larger Big Picture draws everything, in percent (the Rust side knows the same three, `tv.rs`). */
export const BIG_PICTURE_SIZES = [100, 125, 150] as const;
export type BigPictureSize = (typeof BIG_PICTURE_SIZES)[number];

export interface Settings {
  startOn: StartPage;
  /** Off hides the Streaming tab, and nothing of it loads. */
  showStreaming: boolean;
  /** Adding to the library shows the files found first, to check (ux.md §2b); its own checkbox turns it off. */
  showReview: boolean;
  /** The next episode plays by itself when one ends. */
  playNext: boolean;
  /** The languages that come first: a two-letter code, or nothing for the file's own. Subtitles can also be 'off'. */
  audioLanguage: string;
  subtitleLanguage: string;
  /** The app opens in Big Picture: over the whole screen, for a TV and a controller (Plan 8). */
  startInBigPicture: boolean;
  bigPictureSize: BigPictureSize;
  /** A controller that wakes in the normal window is answered with the offer to open Big Picture, once per run. */
  offerBigPicture: boolean;
  /** How wide a poster, a cover or a round tile is, in every grid and row (`media/tileSize.ts`). */
  tileWidth: number;
  /** How much of an album must be in the library for it to show in Albums, in percent; 0 shows every album. */
  albumShare: AlbumShare;
}

export const DEFAULT_SETTINGS: Settings = {
  startOn: 'player',
  showStreaming: true,
  showReview: true,
  playNext: true,
  audioLanguage: '',
  subtitleLanguage: '',
  startInBigPicture: false,
  bigPictureSize: 125,
  offerBigPicture: true,
  tileWidth: TILE_DEFAULT,
  albumShare: 50,
};

const KEY = 'pastelmedia_settings';
const LAST_PAGE_KEY = 'pastelmedia_last_page';

function storage(): Storage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

function read(): Settings {
  try {
    const saved = JSON.parse(storage()?.getItem(KEY) ?? '{}') as Partial<Settings>;
    const code = (v: unknown) => typeof v === 'string' && /^([a-z]{2}|off)?$/.test(v);
    return {
      startOn: (['player', 'music', 'streaming', 'last'] as const).includes(saved.startOn as StartPage) ? (saved.startOn as StartPage) : DEFAULT_SETTINGS.startOn,
      showStreaming: typeof saved.showStreaming === 'boolean' ? saved.showStreaming : DEFAULT_SETTINGS.showStreaming,
      showReview: typeof saved.showReview === 'boolean' ? saved.showReview : DEFAULT_SETTINGS.showReview,
      playNext: typeof saved.playNext === 'boolean' ? saved.playNext : DEFAULT_SETTINGS.playNext,
      audioLanguage: code(saved.audioLanguage) && saved.audioLanguage !== 'off' ? saved.audioLanguage! : DEFAULT_SETTINGS.audioLanguage,
      subtitleLanguage: code(saved.subtitleLanguage) ? saved.subtitleLanguage! : DEFAULT_SETTINGS.subtitleLanguage,
      startInBigPicture: typeof saved.startInBigPicture === 'boolean' ? saved.startInBigPicture : DEFAULT_SETTINGS.startInBigPicture,
      bigPictureSize: BIG_PICTURE_SIZES.includes(saved.bigPictureSize as BigPictureSize) ? (saved.bigPictureSize as BigPictureSize) : DEFAULT_SETTINGS.bigPictureSize,
      offerBigPicture: typeof saved.offerBigPicture === 'boolean' ? saved.offerBigPicture : DEFAULT_SETTINGS.offerBigPicture,
      tileWidth: tileWidthOf(saved.tileWidth),
      albumShare: ALBUM_SHARES.includes(saved.albumShare as AlbumShare) ? (saved.albumShare as AlbumShare) : DEFAULT_SETTINGS.albumShare,
    };
  } catch {
    return DEFAULT_SETTINGS;
  }
}

let current = read();
const listeners = new Set<() => void>();
const notify = () => listeners.forEach((l) => l());

if (typeof window !== 'undefined') {
  // Another window (or a test) changed them.
  window.addEventListener('storage', (e) => {
    if (e.key !== KEY && e.key !== null) return;
    current = read();
    notify();
  });
}

export function getSettings(): Settings {
  return current;
}

export function updateSettings(change: Partial<Settings>): void {
  current = { ...current, ...change };
  try {
    storage()?.setItem(KEY, JSON.stringify(current));
  } catch {
    // Not saved (storage full or blocked): the change still holds until the app closes.
  }
  notify();
}

/** Reads the saved settings again; for tests that change `localStorage` between renders. */
export function reloadSettings(): void {
  current = read();
  notify();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function useSettings(): Settings {
  return useSyncExternalStore(subscribe, getSettings, getSettings);
}

export function rememberLastPage(page: string): void {
  try {
    storage()?.setItem(LAST_PAGE_KEY, page);
  } catch {
    // Nothing to do: "Last page" then opens the player.
  }
}

export function lastPage(): string | null {
  try {
    return storage()?.getItem(LAST_PAGE_KEY) ?? null;
  } catch {
    return null;
  }
}
