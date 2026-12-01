import { act, renderHook } from '@testing-library/react';
import { INITIAL_MEDIA_STATE, type MediaController } from '@pastel-studio/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { reloadSettings, updateSettings } from '../settings';
import type { LibVideo } from './library';
import { useUpNext } from './useUpNext';
import { ASK_AFTER } from './watching';

const none = () => {};
const episode = (n: number): LibVideo => ({ id: `${n}`, title: 'Trigun', year: null, season: 1, episode: n, episodeTitle: null, fileName: `${n}.mkv`, path: `D:/${n}.mkv` });
const media = (more: Partial<MediaController>): MediaController => ({
  ...INITIAL_MEDIA_STATE, duration: 600, playing: true, play: none, pause: none, toggle: none, seek: none, skip: none, setVolume: none, toggleMute: none, setRate: none, ...more,
});

/** Watching episode 1 of a series, with 2 after it. */
function watching(first: Partial<MediaController>) {
  const onPlay = vi.fn();
  const onStop = vi.fn();
  const props = (m: Partial<MediaController>, n = 1) => ({ video: episode(n), next: episode(n + 1), ready: true, media: media(m), chapters: [], onPlay, onStop });
  const hook = renderHook((p: ReturnType<typeof props>) => useUpNext(p), { initialProps: props(first) });
  return { ...hook, onPlay, onStop, to: (m: Partial<MediaController>, n = 1) => hook.rerender(props(m, n)) };
}
const wait = (ms: number) => act(() => vi.advanceTimersByTime(ms));

beforeEach(() => {
  window.localStorage.clear();
  reloadSettings();
  vi.useFakeTimers();
});
afterEach(() => vi.useRealTimers());

describe('What plays next', () => {
  it('comes up for the last seconds and plays after ten, which wait while the video is paused', () => {
    const w = watching({ currentTime: 100 });
    expect(w.result.current.shown).toBe(false);
    w.to({ currentTime: 591 });
    expect(w.result.current).toMatchObject({ shown: true, seconds: 10 });
    wait(4000);
    expect(w.result.current.seconds).toBe(6);
    w.to({ currentTime: 595, playing: false });
    wait(20_000);
    expect(w.result.current.seconds).toBe(6);
    // Its end was reached: it goes on counting
    w.to({ currentTime: 600, playing: false, ended: true });
    wait(6500);
    expect(w.onPlay).toHaveBeenCalledTimes(1);
    expect(w.onPlay).toHaveBeenCalledWith(true);
  });

  it('is put away for the credits, and back when the video is wound back', () => {
    const w = watching({ currentTime: 592 });
    act(() => w.result.current.cancel());
    expect(w.result.current.shown).toBe(false);
    wait(20_000);
    expect(w.onPlay).not.toHaveBeenCalled();
    w.to({ currentTime: 300 });
    w.to({ currentTime: 592 });
    expect(w.result.current).toMatchObject({ shown: true, seconds: 10 });
  });

  it('asks after several that started by themselves, and a key or a press says someone is there', () => {
    const w = watching({ currentTime: 100 });
    for (let n = 1; n <= ASK_AFTER; n++) {
      w.to({ currentTime: 592 }, n);
      wait(10_500);
      expect(w.onPlay).toHaveBeenCalledTimes(n);
      w.to({ currentTime: 2 }, n + 1);
    }
    w.to({ currentTime: 592 }, ASK_AFTER + 1);
    expect(w.result.current).toMatchObject({ shown: true, asking: true, seconds: undefined });
    wait(30_000);
    expect(w.onPlay).toHaveBeenCalledTimes(ASK_AFTER);
    act(() => w.result.current.cancel());
    expect(w.onStop).toHaveBeenCalledTimes(1);
    act(() => void window.dispatchEvent(new Event('pointerdown')));
    expect(w.result.current.asking).toBe(false);
  });

  it('only offers it when episodes do not play by themselves', () => {
    updateSettings({ playNext: false });
    const w = watching({ currentTime: 595 });
    expect(w.result.current).toMatchObject({ shown: true, seconds: undefined, asking: false });
    wait(30_000);
    expect(w.onPlay).not.toHaveBeenCalled();
  });
});
