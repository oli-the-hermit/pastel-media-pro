import { renderHook } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { PageKey } from './pages';
import { useSongBar } from './songBar';

const bar = (page: PageKey, playing: boolean) => renderHook((p: { page: PageKey; playing: boolean }) => useSongBar(p.page, p.playing), { initialProps: { page, playing } });

describe('the bar of the song', () => {
  it('is on Music and the Library, playing or not, and never on the player', () => {
    const { result, rerender } = bar('music', false);
    expect(result.current).toBe(true);
    rerender({ page: 'playlists', playing: false });
    expect(result.current).toBe(true);
    rerender({ page: 'player', playing: true });
    expect(result.current).toBe(false);
  });

  it('is not on Streaming for a song that waits, also when it was heard on the page before', () => {
    const { result, rerender } = bar('streaming', false);
    expect(result.current).toBe(false);
    rerender({ page: 'music', playing: true });
    rerender({ page: 'music', playing: false });
    rerender({ page: 'streaming', playing: false });
    expect(result.current).toBe(false);
  });

  it('is on Streaming while a song plays, and stays once paused there until the page is left', () => {
    const { result, rerender } = bar('music', true);
    rerender({ page: 'streaming', playing: true });
    expect(result.current).toBe(true);
    rerender({ page: 'streaming', playing: false });
    expect(result.current).toBe(true);
    rerender({ page: 'music', playing: false });
    rerender({ page: 'streaming', playing: false });
    expect(result.current).toBe(false);
  });
});
