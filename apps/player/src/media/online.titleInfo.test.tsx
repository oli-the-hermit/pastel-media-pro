import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { libraryChanged } from './library';
import { useTitleInfo } from './online';

const desktop = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@pastel-studio/desktop', async (original) => ({ ...(await original<typeof import('@pastel-studio/desktop')>()), isDesktop: () => true }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: desktop.invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen: () => Promise.resolve(() => {}) }));

afterEach(() => {
  desktop.invoke.mockReset();
});

describe('a title’s page', () => {
  it('reads the title again when the library changes, though its tile stayed the same', async () => {
    // A logo picked in Choose pictures is not on the tile: the title's object is kept as it was (`keepSame`).
    let logo = 'a'.repeat(32);
    desktop.invoke.mockImplementation((cmd: string) => Promise.resolve(cmd === 'title_get' ? { logo, logoTone: 'light', logoOwn: true } : null));
    const film = { id: 'f1', path: 'D:/Films/Heat.mkv' };
    const { result } = renderHook(() => useTitleInfo('movie', film.path, film));
    await waitFor(() => expect(result.current?.logo).toBe('a'.repeat(32)));
    logo = 'b'.repeat(32);
    act(() => libraryChanged());
    await waitFor(() => expect(result.current?.logo).toBe('b'.repeat(32)));
  });
});
