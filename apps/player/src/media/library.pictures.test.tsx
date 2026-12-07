import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { coversCleared, libraryChanged, useCover, useCovers, usePoster } from './library';
import { forgetTileStep } from './pictureStep';

const desktop = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@pastel-studio/desktop', async (original) => ({ ...(await original<typeof import('@pastel-studio/desktop')>()), isDesktop: () => true }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: desktop.invoke }));

const HASH = 'a'.repeat(32);
const OTHER = 'b'.repeat(32);
const ratio = (value: number) => Object.defineProperty(window, 'devicePixelRatio', { value, configurable: true });

beforeEach(() => {
  // The app's own address for pictures, as Tauri makes it, and a browser that gets the one-point picture it is tried with.
  (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = { convertFileSrc: (name: string, protocol: string) => `${protocol}://${name}` };
  vi.stubGlobal(
    'Image',
    class {
      onload?: () => void;
      set src(_: string) {
        queueMicrotask(() => this.onload?.());
      }
    },
  );
});

afterEach(() => {
  desktop.invoke.mockReset();
  libraryChanged();
  ratio(1);
  forgetTileStep();
  vi.unstubAllGlobals();
});

describe('an album’s cover', () => {
  it('is a picture of the cache at the app’s address, whole, asked for once per album', async () => {
    desktop.invoke.mockImplementation((cmd: string, args: { albumId: string }) => Promise.resolve(cmd === 'library_cover' && args.albumId === 'a1' ? HASH : null));
    const first = renderHook(() => useCover('a1'));
    await waitFor(() => expect(first.result.current).toBe(`pmp-art://${HASH}`));
    const several = renderHook(() => useCovers(['a1', 'a2']));
    await waitFor(() => expect(several.result.current).toEqual({ a1: `pmp-art://${HASH}` }));
    expect(desktop.invoke.mock.calls).toEqual([
      ['library_cover', { albumId: 'a1' }],
      ['library_cover', { albumId: 'a2' }],
    ]);
    // A tile drawn again has it at its first drawing: nothing is drawn empty in between
    const drawn: (string | undefined)[] = [];
    renderHook(() => drawn.push(useCover('a1')));
    expect(drawn[0]).toBe(`pmp-art://${HASH}`);
    expect(desktop.invoke).toHaveBeenCalledTimes(2);
  });

  it('is asked for again after the library changed, and an album without one has none', async () => {
    desktop.invoke.mockResolvedValue(HASH);
    const { result, unmount } = renderHook(() => useCover('a1'));
    await waitFor(() => expect(result.current).toBe(`pmp-art://${HASH}`));
    unmount();
    act(() => libraryChanged());
    desktop.invoke.mockResolvedValue(null);
    const after = renderHook(() => useCover('a1'));
    expect(after.result.current).toBeUndefined();
    await waitFor(() => expect(desktop.invoke).toHaveBeenCalledTimes(2));
    expect(after.result.current).toBeUndefined();
    // The songs that are of no album ask for nothing
    renderHook(() => useCover(''));
    expect(desktop.invoke).toHaveBeenCalledTimes(2);
  });

  it('is asked for again by the tiles on screen after the cache was cleared', async () => {
    desktop.invoke.mockResolvedValue(HASH);
    const { result } = renderHook(() => useCover('a1'));
    await waitFor(() => expect(result.current).toBe(`pmp-art://${HASH}`));
    // The one found online is gone; the album's lookup finds another
    desktop.invoke.mockResolvedValue(OTHER);
    act(() => coversCleared());
    await waitFor(() => expect(result.current).toBe(`pmp-art://${OTHER}`));
    expect(desktop.invoke).toHaveBeenCalledTimes(2);
  });

  it('is asked for again by the one page that follows the library, while it stays open', async () => {
    desktop.invoke.mockResolvedValue(null);
    const { result, rerender } = renderHook(({ again }) => useCover('a1', again), { initialProps: { again: 0 } });
    await waitFor(() => expect(desktop.invoke).toHaveBeenCalledTimes(1));
    expect(result.current).toBeUndefined();
    // Its cover was found online meanwhile: the library says it changed, and the page that is open shows it
    desktop.invoke.mockResolvedValue(HASH);
    act(() => libraryChanged());
    rerender({ again: 1 });
    await waitFor(() => expect(result.current).toBe(`pmp-art://${HASH}`));
    expect(desktop.invoke).toHaveBeenCalledTimes(2);
  });
});

describe('a tile’s picture', () => {
  it('is the small copy at a desk and the medium one where the window is drawn much larger', async () => {
    forgetTileStep();
    const { result } = renderHook(() => usePoster(OTHER));
    await waitFor(() => expect(result.current).toBe(`pmp-art://${OTHER}-s`));
    act(() => {
      ratio(3);
      window.dispatchEvent(new Event('resize'));
    });
    await waitFor(() => expect(result.current).toBe(`pmp-art://${OTHER}-m`));
    // The whole picture is the same one everywhere
    const whole = renderHook(() => usePoster(OTHER, 'full'));
    await waitFor(() => expect(whole.result.current).toBe(`pmp-art://${OTHER}`));
  });
});
