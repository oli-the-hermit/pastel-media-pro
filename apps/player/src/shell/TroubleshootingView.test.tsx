import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { strings } from '../strings';
import { TroubleshootingView } from './TroubleshootingView';

afterEach(() => vi.unstubAllGlobals());

describe('TroubleshootingView', () => {
  it('says where to report a problem', () => {
    render(<TroubleshootingView />);
    expect(screen.getByRole('heading', { name: strings.help.issuesTitle })).toBeTruthy();
    expect(screen.getByText(strings.help.issues)).toBeTruthy();
  });

  it('copies the speed report and shows it', async () => {
    const user = userEvent.setup();
    render(<TroubleshootingView />);
    await user.click(screen.getByRole('button', { name: strings.speed.copy }));
    const shown = await screen.findByLabelText(strings.speed.copy, { selector: 'pre' });
    expect(shown.textContent).toContain('Pastel Media Pro speed report');
    expect(await navigator.clipboard.readText()).toContain('Controllers seen');
  });

  it('lists the keys and the controller buttons that arrive while the input test is open', async () => {
    const pad = { index: 0, id: 'Test pad', mapping: 'standard', buttons: [{ pressed: false }, { pressed: true }], axes: [0.04, -1] };
    vi.stubGlobal('navigator', Object.assign(Object.create(navigator), { getGamepads: () => [pad, null] }));
    const user = userEvent.setup();
    render(<TroubleshootingView />);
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
    expect(toggle.textContent).toBe(strings.speed.testStop);
    await user.click(toggle);
    expect(screen.queryByText(strings.speed.testHint)).toBeNull();
  });
});
