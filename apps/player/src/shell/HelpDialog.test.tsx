import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import { version } from '../../package.json';
import { strings } from '../strings';
import { HelpDialog } from './HelpDialog';

const h = strings.help;

describe('HelpDialog', () => {
  it('opens on a list of places to go, and says where to report a problem', () => {
    render(<HelpDialog open onClose={() => {}} />);
    expect(screen.getByRole('dialog', { name: h.title })).toBeTruthy();
    for (const name of [h.startTitle, h.keysTitle, h.aboutTitle]) expect(screen.getByRole('button', { name: new RegExp('^' + name) })).toBeTruthy();
    expect(screen.getByText(new RegExp(h.issues.slice(0, 30)))).toBeTruthy();
    // Nothing of a page yet
    expect(screen.queryByText(h.play)).toBeNull();
  });

  it('shows each page under its own title, with a way back to the list', async () => {
    render(<HelpDialog open onClose={() => {}} />);
    await userEvent.click(screen.getByRole('button', { name: new RegExp('^' + h.startTitle) }));
    expect(screen.getByRole('dialog', { name: h.startTitle })).toBeTruthy();
    expect(screen.getByText(h.play)).toBeTruthy();
    expect(screen.getByText(h.library)).toBeTruthy();
    await userEvent.click(screen.getByRole('button', { name: h.back }));
    expect(screen.getByRole('dialog', { name: h.title })).toBeTruthy();

    await userEvent.click(screen.getByRole('button', { name: new RegExp('^' + h.keysTitle) }));
    expect(screen.getByRole('dialog', { name: h.keysTitle })).toBeTruthy();
    // The three groups, each with every one of its keys
    for (const title of [h.keysHint, h.pageKeysHint, h.padTitle]) expect(screen.getByRole('heading', { name: title })).toBeTruthy();
    for (const [keys, what] of [...h.keys, ...h.pageKeys, ...h.pad]) {
      // The page shows a run of spaces as one, as every page does.
      expect(screen.getAllByText(keys.replace(/\s+/g, ' ')).length).toBeGreaterThan(0);
      expect(screen.getAllByText(what).length).toBeGreaterThan(0);
    }
    expect(screen.getByText(h.padHint)).toBeTruthy();
    await userEvent.click(screen.getByRole('button', { name: h.back }));

    await userEvent.click(screen.getByRole('button', { name: new RegExp('^' + h.aboutTitle) }));
    expect(screen.getByRole('dialog', { name: h.aboutTitle })).toBeTruthy();
    expect(screen.getByText(strings.about.version(version))).toBeTruthy();
    expect(screen.getByText(strings.about.libmpv)).toBeTruthy();
  });

  it('starts at the list each time it opens', async () => {
    const { rerender } = render(<HelpDialog open onClose={() => {}} />);
    await userEvent.click(screen.getByRole('button', { name: new RegExp('^' + h.aboutTitle) }));
    rerender(<HelpDialog open={false} onClose={() => {}} />);
    rerender(<HelpDialog open onClose={() => {}} />);
    expect(screen.getByRole('dialog', { name: h.title })).toBeTruthy();
  });
});
