import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { version } from '../../package.json';
import { strings } from '../strings';
import { AboutView } from './AboutView';

afterEach(() => vi.unstubAllGlobals());

describe('AboutView', () => {
  it('shows the version and the LGPL note', () => {
    render(<AboutView />);
    expect(screen.getByText(strings.about.version(version))).toBeTruthy();
    expect(screen.getByText(strings.about.libmpv)).toBeTruthy();
  });

  it("shows TMDB's logo and the line their terms ask for", () => {
    render(<AboutView />);
    expect(screen.getByRole('img', { name: strings.about.tmdbLogo }).getAttribute('src')).toBe('tmdb.svg');
    expect(screen.getByText(/not endorsed, certified, or otherwise approved by TMDB/)).toBeTruthy();
  });

  it('opens and closes the shipped notices', async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response('libmpv and FFmpeg'));
    vi.stubGlobal('fetch', fetchMock);
    render(<AboutView />);
    const button = screen.getByRole('button', { name: strings.about.showNotices });
    await userEvent.click(button);
    expect(fetchMock).toHaveBeenCalledWith('licenses/third-party-notices.txt');
    expect(await screen.findByText('libmpv and FFmpeg')).toBeTruthy();
    expect(button.getAttribute('aria-expanded')).toBe('true');
    await userEvent.click(button);
    expect(screen.queryByText('libmpv and FFmpeg')).toBeNull();
  });

  it('says where the text is when it cannot load', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response('', { status: 404 })));
    render(<AboutView />);
    await userEvent.click(screen.getByRole('button', { name: strings.about.showLgpl }));
    expect(await screen.findByText(strings.about.textMissing)).toBeTruthy();
  });

  it('copies the speed report and shows it', async () => {
    const user = userEvent.setup();
    render(<AboutView />);
    await user.click(screen.getByRole('button', { name: strings.speed.copy }));
    const shown = await screen.findByLabelText(strings.speed.copy, { selector: 'pre' });
    expect(shown.textContent).toContain('Pastel Media Pro speed report');
    expect(await navigator.clipboard.readText()).toContain('Controllers seen');
  });

  it('lists the keys and the controller buttons that arrive while the input test is open', async () => {
    const pad = { index: 0, id: 'Test pad', mapping: 'standard', buttons: [{ pressed: false }, { pressed: true }], axes: [0.04, -1] };
    vi.stubGlobal('navigator', Object.assign(Object.create(navigator), { getGamepads: () => [pad, null] }));
    const user = userEvent.setup();
    render(<AboutView />);
    const toggle = screen.getByRole('button', { name: strings.speed.test });
    await user.click(toggle);
    expect(screen.getByText(strings.speed.noKeys)).toBeTruthy();
    await user.keyboard('{ArrowUp}');
    expect(screen.getByText('ArrowUp')).toBeTruthy();
    expect(await screen.findByText(strings.speed.padNow('Test pad', 'standard', '1', '0 -1'))).toBeTruthy();
    // The report made afterwards holds what was seen.
    await user.click(screen.getByRole('button', { name: strings.speed.copy }));
    const shown = await screen.findByLabelText(strings.speed.copy, { selector: 'pre' });
    expect(shown.textContent).toContain('Keys seen: ArrowUp');
    expect(shown.textContent).toContain('Test pad (standard, 2 buttons, 2 axes; pressed 1)');
    await user.click(toggle);
    expect(screen.queryByText(strings.speed.testHint)).toBeNull();
  });
});
