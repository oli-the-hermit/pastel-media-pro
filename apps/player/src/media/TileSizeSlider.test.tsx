import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { getSettings, reloadSettings, updateSettings } from '../settings';
import { enterBigPicture, resetBigPicture } from '../shell/bigPicture';
import { strings } from '../strings';
import { TileSizeSlider, useTileSize } from './TileSizeSlider';
import { TILE_DEFAULT, TILE_MAX, TILE_MIN, tileWidthOf, tileWidths } from './tileSize';

// The desktop app, stood in for: Big Picture is its alone.
vi.mock('@pastel-studio/desktop', async (original) => ({ ...(await original<typeof import('@pastel-studio/desktop')>()), isDesktop: () => true }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: (_cmd: string, args?: { on: boolean; size: number }) => Promise.resolve({ on: args?.on, size: args?.size, asked: false }) }));
vi.mock('../desktop', () => ({ closeMini: () => Promise.resolve() }));

function Page() {
  useTileSize();
  return <TileSizeSlider />;
}

const token = (name: string) => document.documentElement.style.getPropertyValue(name);
const widths = () => [token('--ps-title-tile-width'), token('--ps-title-tile-width-wide')];
const slider = () => screen.getByRole('slider', { name: strings.lists.tileSize });

beforeEach(() => {
  window.localStorage.clear();
  reloadSettings();
});
afterEach(() => {
  resetBigPicture();
  document.documentElement.removeAttribute('style');
});

describe('The size of the tiles', () => {
  it('is a slider that sets the design system’s two tile widths, and is kept', async () => {
    const user = userEvent.setup();
    render(<Page />);
    // The usual size sets nothing: the design system's own tokens hold
    expect(slider().getAttribute('aria-valuetext')).toBe(strings.lists.tileSizeValue(TILE_DEFAULT));
    expect(widths()).toEqual(['', '']);
    slider().focus();
    await user.keyboard('{ArrowRight}{ArrowRight}');
    expect(getSettings().tileWidth).toBe(180);
    // A 16:9 tile is 1.6 times a poster, as in the design system
    expect(widths()).toEqual(['180px', '288px']);
    expect(JSON.parse(window.localStorage.getItem('pastelmedia_settings') ?? '{}')).toMatchObject({ tileWidth: 180 });
    await user.keyboard('{End}');
    expect(getSettings().tileWidth).toBe(TILE_MAX);
    await user.keyboard('{Home}');
    expect(widths()).toEqual([`${TILE_MIN}px`, `${TILE_MIN * 1.6}px`]);
    // Back at the usual size, nothing is set any more
    act(() => updateSettings({ tileWidth: TILE_DEFAULT }));
    expect(widths()).toEqual(['', '']);
  });

  it('is not shown in Big Picture, where the size chosen at the desk is kept, a quarter wider', async () => {
    updateSettings({ tileWidth: 200 });
    render(<Page />);
    expect(widths()).toEqual(['200px', '320px']);
    await act(() => enterBigPicture());
    expect(screen.queryByRole('slider')).toBeNull();
    expect(widths()).toEqual(['250px', '400px']);
  });

  it('reads a saved size as a whole step within its range, and anything else as the usual one', () => {
    expect([tileWidthOf(163), tileWidthOf(20), tileWidthOf(9000), tileWidthOf('200'), tileWidthOf(undefined), tileWidthOf(Number.NaN)]).toEqual([160, TILE_MIN, TILE_MAX, TILE_DEFAULT, TILE_DEFAULT, TILE_DEFAULT]);
    window.localStorage.setItem('pastelmedia_settings', JSON.stringify({ tileWidth: 'wide' }));
    reloadSettings();
    expect(getSettings().tileWidth).toBe(TILE_DEFAULT);
    expect(tileWidths(160, true)).toEqual({ poster: 200, wide: 320 });
  });
});
