import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { reloadSettings, updateSettings } from '../settings';
import { strings } from '../strings';
import { blockedInBigPicture, enterBigPicture, isBigPicture, resetBigPicture } from './bigPicture';
import { resetBigPictureOffer, useBigPictureDialogs, type BigPictureDialogs } from './BigPictureDialogs';

// The desktop app, stood in for.
const desktop = vi.hoisted(() => ({ invoke: vi.fn(), close: vi.fn(() => Promise.resolve()) }));
vi.mock('@pastel-studio/desktop', async (original) => ({
  ...(await original<typeof import('@pastel-studio/desktop')>()),
  isDesktop: () => true,
  closeWindow: desktop.close,
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: desktop.invoke }));
vi.mock('../desktop', () => ({ closeMini: () => Promise.resolve() }));

const b = strings.bigPicture;
const notify = vi.fn();
let hook: BigPictureDialogs;

function Harness() {
  hook = useBigPictureDialogs(notify);
  return <>{hook.dialogs}</>;
}

beforeEach(() => {
  reloadSettings();
  desktop.invoke.mockImplementation((_cmd: string, args?: { on: boolean; size: number }) => Promise.resolve({ on: args?.on, size: args?.size, asked: false }));
});

afterEach(() => {
  resetBigPicture();
  resetBigPictureOffer();
  desktop.invoke.mockReset();
  desktop.close.mockClear();
  notify.mockClear();
});

describe('Back on a first page', () => {
  it('is left alone in the normal window', () => {
    render(<Harness />);
    expect(hook.rootBack()).toBe(false);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('in Big Picture opens a menu, with the focus on leaving, that leaves Big Picture', async () => {
    render(<Harness />);
    await act(() => enterBigPicture());
    act(() => {
      expect(hook.rootBack()).toBe(true);
    });
    const leave = await screen.findByRole('button', { name: b.leave });
    await waitFor(() => expect(document.activeElement).toBe(leave));
    await userEvent.click(leave);
    await waitFor(() => expect(isBigPicture()).toBe(false));
    await waitFor(() => expect(screen.queryByRole('button', { name: b.leave })).toBeNull());
  });

  it('in Big Picture can close the app', async () => {
    render(<Harness />);
    await act(() => enterBigPicture());
    act(() => void hook.rootBack());
    await userEvent.click(await screen.findByRole('button', { name: b.close }));
    expect(desktop.close).toHaveBeenCalledTimes(1);
  });
});

describe('a controller that wakes', () => {
  it('is offered Big Picture once, and the press that woke it does nothing else', async () => {
    render(<Harness />);
    act(() => {
      expect(hook.padWoke()).toBe(true);
    });
    const yes = await screen.findByRole('button', { name: b.offerYes });
    await waitFor(() => expect(document.activeElement).toBe(yes));
    // From now on the controller does what it is asked.
    expect(hook.padWoke()).toBe(false);
    await userEvent.click(yes);
    await waitFor(() => expect(isBigPicture()).toBe(true));
    expect(desktop.invoke).toHaveBeenCalledWith('tv_set', { on: true, size: 125 });
  });

  it('can say "not now", and is not asked again', async () => {
    render(<Harness />);
    act(() => void hook.padWoke());
    await userEvent.click(await screen.findByRole('button', { name: b.offerNo }));
    await waitFor(() => expect(screen.queryByRole('button', { name: b.offerNo })).toBeNull());
    expect(isBigPicture()).toBe(false);
    expect(hook.padWoke()).toBe(false);
  });

  it('is not offered it in Big Picture, nor when the setting is off', async () => {
    updateSettings({ offerBigPicture: false });
    render(<Harness />);
    expect(hook.padWoke()).toBe(false);
    updateSettings({ offerBigPicture: true });
    await act(() => enterBigPicture());
    expect(hook.padWoke()).toBe(false);
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});

describe('what Big Picture keeps from happening', () => {
  it('is told in a toast', async () => {
    render(<Harness />);
    await act(() => enterBigPicture());
    expect(blockedInBigPicture()).toBe(true);
    expect(notify).toHaveBeenCalledWith(b.notHere, 'info');
  });

  it('a window that refuses Big Picture is told too', async () => {
    desktop.invoke.mockImplementation(() => Promise.reject('no window'));
    render(<Harness />);
    await act(() => enterBigPicture());
    expect(notify).toHaveBeenCalledWith(b.failed('no window'), 'error');
  });
});
