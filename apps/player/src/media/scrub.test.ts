import { renderHook, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { frameAt, useScrub, type Scrub } from './scrub';

const desktop = vi.hoisted(() => ({ on: true, invoke: vi.fn(), heard: [] as ((e: { payload: string }) => void)[], stopped: 0 }));
vi.mock('@pastel-studio/desktop', async (original) => ({ ...(await original<typeof import('@pastel-studio/desktop')>()), isDesktop: () => desktop.on }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: desktop.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: (_name: string, heard: (e: { payload: string }) => void) => {
    desktop.heard.push(heard);
    return Promise.resolve(() => {
      desktop.stopped += 1;
    });
  },
}));
vi.mock('./library', async (original) => ({ ...(await original<typeof import('./library')>()), ownAddress: (name: string) => Promise.resolve(`art://${name}`) }));

afterEach(() => {
  desktop.on = true;
  desktop.invoke.mockReset();
  desktop.heard.length = 0;
  desktop.stopped = 0;
});

// A film of two hours and five minutes: 750 frames, eight sheets, the last one half full.
const film: Scrub = { key: 'k'.repeat(32), every: 10, width: 240, height: 136, columns: 10, rows: 10, count: 750, sheets: 8 };

describe('frameAt', () => {
  it('finds the frame made at or just before a moment, in its sheet', () => {
    expect(frameAt(film, 0)).toEqual({ sheet: 0, index: 0, rows: 10 });
    expect(frameAt(film, 9.9)).toEqual({ sheet: 0, index: 0, rows: 10 });
    expect(frameAt(film, 10)).toEqual({ sheet: 0, index: 1, rows: 10 });
    expect(frameAt(film, 999)).toEqual({ sheet: 0, index: 99, rows: 10 });
    expect(frameAt(film, 1000)).toEqual({ sheet: 1, index: 0, rows: 10 });
    expect(frameAt(film, 3725)).toEqual({ sheet: 3, index: 72, rows: 10 });
  });

  it('says how many rows the last sheet has, and stays inside the video', () => {
    // Frames 700 to 749: five rows.
    expect(frameAt(film, 7005)).toEqual({ sheet: 7, index: 0, rows: 5 });
    expect(frameAt(film, 7499)).toEqual({ sheet: 7, index: 49, rows: 5 });
    expect(frameAt(film, 99999)).toEqual({ sheet: 7, index: 49, rows: 5 });
    expect(frameAt(film, -4)).toEqual({ sheet: 0, index: 0, rows: 10 });
    // A row that is not full still counts.
    expect(frameAt({ ...film, count: 23, sheets: 1 }, 225)).toEqual({ sheet: 0, index: 22, rows: 3 });
  });

  it('has nothing for a video without frames', () => {
    expect(frameAt({ ...film, count: 0, sheets: 0 }, 50)).toBeNull();
    expect(frameAt(film, Number.NaN)).toBeNull();
  });

  it('has nothing for a moment whose frame is of another moment of the video', () => {
    const sparse = { ...film, far: [41, 42] };
    expect(frameAt(sparse, 409)).toEqual({ sheet: 0, index: 40, rows: 10 });
    expect(frameAt(sparse, 410)).toBeNull();
    expect(frameAt(sparse, 429.9)).toBeNull();
    expect(frameAt(sparse, 430)).toEqual({ sheet: 0, index: 43, rows: 10 });
  });
});

describe('useScrub', () => {
  it('asks for the frames of the video that plays, and again when the app says they are ready', async () => {
    desktop.invoke.mockResolvedValueOnce(null).mockResolvedValue(film);
    const { result, rerender, unmount } = renderHook(({ path }) => useScrub(path), { initialProps: { path: 'D:/Films/Heat.mkv' as string | null } });
    await waitFor(() => expect(desktop.invoke).toHaveBeenCalledWith('scrub_want', { path: 'D:/Films/Heat.mkv' }));
    await waitFor(() => expect(desktop.heard).toHaveLength(1));
    expect(result.current).toBeNull();
    // Another video's frames are ready: not ours.
    desktop.heard[0]({ payload: 'D:/Films/Stalker.mkv' });
    expect(desktop.invoke).toHaveBeenCalledTimes(1);
    desktop.heard[0]({ payload: 'D:/Films/Heat.mkv' });
    await waitFor(() => expect(result.current?.count).toBe(750));
    expect(result.current?.urls).toHaveLength(8);
    expect(result.current?.urls[7]).toBe(`art://scrub/${film.key}/7`);
    // The next video starts without the last one's frames.
    desktop.invoke.mockResolvedValue(null);
    rerender({ path: 'D:/Films/Stalker.mkv' });
    expect(result.current).toBeNull();
    expect(desktop.stopped).toBe(1);
    unmount();
    await waitFor(() => expect(desktop.stopped).toBe(2));
  });

  it('asks nothing outside the desktop app, or with no video', () => {
    const none = renderHook(() => useScrub(null));
    expect(none.result.current).toBeNull();
    desktop.on = false;
    renderHook(() => useScrub('D:/Films/Heat.mkv'));
    expect(desktop.invoke).not.toHaveBeenCalled();
  });
});
