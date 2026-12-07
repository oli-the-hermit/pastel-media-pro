import { act, renderHook } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { forgetTileStep, tileStep, tileStepNow, useTileStep } from './pictureStep';

describe('tileStep', () => {
  it('is the small copy at a desk, also on a screen drawn at one and a half', () => {
    expect(tileStep(160, 256, 1)).toBe('s');
    expect(tileStep(160, 256, 1.5)).toBe('s');
  });

  it('is the small copy on a TV drawn up to one and a half times, where it still has the points', () => {
    expect(tileStep(200, 320, 1)).toBe('s');
    expect(tileStep(200, 320, 1.25)).toBe('s');
    expect(tileStep(200, 320, 1.5)).toBe('s');
  });

  it('is the medium copy once a tile is drawn with more points than the small copy has', () => {
    // A TV whose own scale is 150 %, with Big Picture at 150 %
    expect(tileStep(200, 320, 2.25)).toBe('m');
    // A 4K TV at 300 %
    expect(tileStep(200, 320, 3)).toBe('m');
    // A desk's screen at 250 %: the poster tile alone asks for it
    expect(tileStep(160, 100, 2.5)).toBe('m');
    // At 200 % the 16:9 tile does, the poster tile not yet
    expect(tileStep(160, 256, 2)).toBe('m');
    expect(tileStep(160, 100, 2)).toBe('s');
  });
});

describe('the step of the window', () => {
  const root = document.documentElement;
  const ratio = (value: number) => Object.defineProperty(window, 'devicePixelRatio', { value, configurable: true });

  afterEach(() => {
    ratio(1);
    root.removeAttribute('style');
    delete root.dataset.psMode;
    forgetTileStep();
  });

  it('follows the size the window is drawn at and the tiles of the TV mode', async () => {
    forgetTileStep();
    const { result } = renderHook(() => useTileStep());
    expect(result.current).toBe('s');

    // Big Picture: the tiles grow (the design system's mode), then the window is drawn larger
    await act(async () => {
      root.style.setProperty('--ps-title-tile-width', '200px');
      root.style.setProperty('--ps-title-tile-width-wide', '320px');
      root.dataset.psMode = 'tv';
      await Promise.resolve();
    });
    expect(result.current).toBe('s');
    act(() => {
      ratio(2.25);
      window.dispatchEvent(new Event('resize'));
    });
    expect(result.current).toBe('m');
    expect(tileStepNow()).toBe('m');

    // Left again
    act(() => {
      ratio(1);
      window.dispatchEvent(new Event('resize'));
    });
    expect(result.current).toBe('s');
  });
});
