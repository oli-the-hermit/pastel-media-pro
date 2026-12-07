/**
 * The size of the tiles (the user's of 2026-12-07: Pastel Studio Pro's tile size slider, for Music and Streaming).
 * One width for the whole app, kept with the settings: that of a poster, a cover or a round tile. A 16:9 tile and
 * an episode's card are 1.6 times as wide, as in the design system (256 to 160).
 *
 * Nothing of the design system changes: its grids and rows take their tiles' width from two tokens, and the app
 * sets those on the root. `pictureStep.ts` reads the same two, so tiles drawn wider than the small copy of a
 * picture ask for the larger one. In Big Picture the design system's tiles are a quarter wider (200 to 160); the
 * size chosen at the desk is kept there, a quarter wider too.
 */

/** The design system's own width, at a desk: nothing is set on the root while this is the size. */
export const TILE_DEFAULT = 160;
export const TILE_MIN = 100;
export const TILE_MAX = 400;
export const TILE_STEP = 10;
/** Where the slider's track has a gap: small, the usual, large, very large. */
export const TILE_PRESETS = [120, 160, 220, 300] as const;

const WIDE = 1.6;
const TV = 1.25;
const POSTER_TOKEN = '--ps-title-tile-width';
const WIDE_TOKEN = '--ps-title-tile-width-wide';

/** A saved or dragged value as a size: a whole step within the range; the usual one for anything else. */
export function tileWidthOf(value: unknown): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return TILE_DEFAULT;
  return Math.min(TILE_MAX, Math.max(TILE_MIN, Math.round(value / TILE_STEP) * TILE_STEP));
}

/** The two widths the tiles have for this size, in the page's points. */
export function tileWidths(width: number, tv: boolean): { poster: number; wide: number } {
  const poster = Math.round(width * (tv ? TV : 1));
  return { poster, wide: Math.round(poster * WIDE) };
}

/** Gives every grid and row of tiles this size. The usual size sets nothing: the design system's own holds. */
export function applyTileWidth(width: number, tv: boolean): void {
  const root = document.documentElement.style;
  if (width === TILE_DEFAULT) {
    root.removeProperty(POSTER_TOKEN);
    root.removeProperty(WIDE_TOKEN);
    return;
  }
  const { poster, wide } = tileWidths(width, tv);
  root.setProperty(POSTER_TOKEN, `${poster}px`);
  root.setProperty(WIDE_TOKEN, `${wide}px`);
}
