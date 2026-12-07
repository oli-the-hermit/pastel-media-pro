/**
 * Which copy of a picture a tile asks for (Plan 8, Round O). The cache has a small copy of every poster, backdrop
 * and episode picture for tiles (342 and 480 points wide, `art.rs`). At a desk that is more than a tile shows; on a
 * TV, where tiles are wider and the whole window is drawn larger, or on a very dense screen, a tile is drawn with
 * more points than the small copy has, and it looks soft. There the tile asks for the medium copy (twice as wide,
 * made by the app the first time it is asked for).
 *
 * The choice is one for the whole window: it follows the design system's tile widths (larger in its TV mode) and how
 * many of the screen's points one of the page's is (the screen's own scale times Big Picture's size).
 */
import { useSyncExternalStore } from 'react';

/** `s`: the small copy. `m`: the medium one. */
export type TileStep = 's' | 'm';

/** How wide the small copies are (`art.rs`, `small_width`). */
const SMALL = { poster: 342, wide: 480 };
/** The design system's narrowest tiles at a desk, for where its tokens can't be read. */
const AT_A_DESK = { poster: 160, wide: 256 };

/**
 * The copy for tiles this wide (the narrowest poster tile and the narrowest 16:9 one, in the page's points) where
 * one of the page's points is `ratio` of the screen's: the medium one once either is drawn with more points than
 * its small copy has. A grid stretches its tiles a little past the narrowest; that little is not counted, a picture
 * drawn a tenth larger than it is looks the same.
 */
export function tileStep(poster: number, wide: number, ratio: number): TileStep {
  return poster * ratio > SMALL.poster || wide * ratio > SMALL.wide ? 'm' : 's';
}

function measured(): TileStep {
  if (typeof window === 'undefined') return 's';
  const style = getComputedStyle(document.documentElement);
  const token = (name: string, otherwise: number) => parseFloat(style.getPropertyValue(name)) || otherwise;
  return tileStep(token('--ps-title-tile-width', AT_A_DESK.poster), token('--ps-title-tile-width-wide', AT_A_DESK.wide), window.devicePixelRatio || 1);
}

let step: TileStep | undefined;
let watching = false;
const listeners = new Set<() => void>();

function follow(): void {
  const next = measured();
  if (next === step) return;
  step = next;
  listeners.forEach((l) => l());
}

/** Measured once, then again when what it depends on changes: the window's size or scale, the design system's mode. */
function watch(): TileStep {
  step ??= measured();
  if (watching || typeof window === 'undefined') return step;
  watching = true;
  // Big Picture's size and a move to another screen change the page's size in its own points.
  window.addEventListener('resize', follow);
  new MutationObserver(follow).observe(document.documentElement, { attributes: true, attributeFilter: ['data-ps-mode', 'style'] });
  return step;
}

/** The copy tiles ask for now. */
export function tileStepNow(): TileStep {
  return watch();
}

const subscribe = (listener: () => void) => {
  watch();
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** The copy tiles ask for; what uses it is drawn again when it changes (Big Picture entered or left). */
export function useTileStep(): TileStep {
  return useSyncExternalStore(subscribe, tileStepNow, tileStepNow);
}

/** For tests: measured again from nothing. */
export function forgetTileStep(): void {
  step = undefined;
  follow();
}
