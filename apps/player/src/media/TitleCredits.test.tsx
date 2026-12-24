import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { strings } from '../strings';
import type { Credit, TitleInfo } from './online';
import { TitleCredits, hasCredits } from './TitleCredits';

const person = (id: number, name: string, role: string): Credit => ({ id, name, role, face: null });
const INFO: TitleInfo = {
  tagline: 'Truth matters.', certification: 'TV-14', originalTitle: 'Law & Order', status: null, studios: ['NBC'], saga: null, inSaga: [], similar: [],
  logo: null, logoTone: null, backdrop: null, backdropOf: null, look: false, reasons: [],
  cast: ['Sam', 'Jesse', 'Hugh', 'Odelya', 'Reid', 'Tony'].map((name, i) => person(i, name, `Part ${i}`)),
  crew: [person(20, 'Dick', 'Creator'), ...['Richard', 'René', 'Ed', 'Rick'].map((name, i) => person(30 + i, name, 'Writer'))],
};
const v = strings.videos;
const under = (list: HTMLElement, name: string) => [...(within(list).getByText(name).parentElement?.querySelectorAll('dd') ?? [])].map((d) => d.textContent);

describe('A title’s credits, beside its text', () => {
  it('quotes the tagline, and names the first of the cast with who made it', () => {
    const { container } = render(<TitleCredits info={INFO} title="Law & Order" languages={{ audio: ['English'], subtitles: [] }} onPerson={() => {}} />);
    expect(screen.getByText('“Truth matters.”')).toBeTruthy();
    const list = container.querySelector('dl')!;
    expect([...list.querySelectorAll('dt')].map((d) => d.textContent)).toEqual([v.cast, v.creator, v.writer, v.studio, strings.details.audio]);
    expect(under(list, v.cast)).toEqual(['Sam', 'Jesse', 'Hugh', 'Odelya']);
    expect(under(list, v.writer)).toEqual(['Richard', 'René', 'Ed']);
    // One that comes in quotation marks keeps its own
    expect(v.tagline('"Be afraid."')).toBe('"Be afraid."');
  });

  it('shows everyone, by face and part, behind its button, and opens someone from there', async () => {
    const opened = vi.fn();
    const user = userEvent.setup();
    render(<TitleCredits info={INFO} title="Law & Order" onPerson={opened} />);
    await user.click(screen.getByRole('button', { name: v.allCredits }));
    const dialog = screen.getByRole('dialog', { name: v.credits });
    expect(within(dialog).getAllByText(/^Part \d$/)).toHaveLength(6);
    expect(under(dialog, v.writer)).toHaveLength(4);
    await user.click(within(dialog).getByRole('button', { name: 'Tony' }));
    expect(opened).toHaveBeenCalledWith(INFO.cast[5]);
  });

  it('has no button when there is nobody else to show, and nothing at all when nothing is known', () => {
    render(<TitleCredits info={{ ...INFO, cast: [], crew: INFO.crew.slice(0, 2) }} title="Law & Order" onPerson={() => {}} />);
    expect(screen.queryByRole('button', { name: v.allCredits })).toBeNull();
    expect(hasCredits(null, 'Heat', { audio: [], subtitles: [] })).toBe(false);
    expect(hasCredits({ ...INFO, tagline: null, studios: [], cast: [], crew: [] }, 'Law & Order')).toBe(false);
  });
});
