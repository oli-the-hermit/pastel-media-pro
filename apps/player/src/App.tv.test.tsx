import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { enterSpatialControl } from '@pastel-studio/react';
import { App } from './App';
import { reloadSettings } from './settings';
import { strings } from './strings';

// Big Picture is the desktop app's: here it is simply on.
vi.mock('./shell/bigPicture', async (original) => ({
  ...(await original<typeof import('./shell/bigPicture')>()),
  useBigPictureWindow: () => true,
  useBigPicture: () => true,
  isBigPicture: () => true,
}));

const bar = () => screen.getByRole('navigation', { name: strings.nav.label });

beforeEach(() => reloadSettings());

describe('App in Big Picture', () => {
  it('has the sections in a bar at the top, with Back before them, and no menu at the side', async () => {
    const user = userEvent.setup();
    render(<App />);
    expect(bar().classList.contains('ps-section-bar')).toBe(true);
    expect(document.querySelector('.ps-nav-rail')).toBeNull();
    // No profile menu: Settings stay in the normal window.
    expect(screen.queryByRole('button', { name: strings.account.defaultName })).toBeNull();
    const buttons = within(bar()).getAllByRole('button').map((b) => b.getAttribute('aria-label') ?? b.textContent);
    expect(buttons[0]).toBe(strings.bigPicture.back);
    expect(buttons.at(-1)).toBe(strings.bigPicture.leave);
    // Nothing to open from here: the empty player says where to go.
    expect(screen.getByText(strings.bigPicture.nothingPlaying)).toBeTruthy();
    await user.click(within(bar()).getByRole('button', { name: strings.pages.music.label }));
    expect(within(bar()).getByRole('button', { name: strings.pages.music.label }).getAttribute('aria-current')).toBe('page');
    expect(document.querySelector('section.is-active')?.textContent).toContain(strings.library.noFolders);
  });

  it('offers to leave Big Picture or to close the app with Back on a first page', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(within(bar()).getByRole('button', { name: strings.bigPicture.back }));
    const menu = screen.getByRole('dialog', { name: strings.bigPicture.menuTitle });
    expect(within(menu).getByRole('button', { name: strings.bigPicture.leave })).toBeTruthy();
    expect(within(menu).getByRole('button', { name: strings.bigPicture.close })).toBeTruthy();
  });

  it('marks the window for the arrows, and brings a keyboard up for a field that is gone into', async () => {
    render(<App />);
    const shell = document.querySelector<HTMLElement>('[data-mp-shell]')!;
    expect(shell.contains(bar())).toBe(true);
    const field = document.createElement('input');
    shell.querySelector('section.is-active')!.append(field);
    field.focus();
    enterSpatialControl(field);
    expect(await screen.findByRole('dialog', { name: 'Keyboard' })).toBeTruthy();
  });
});
