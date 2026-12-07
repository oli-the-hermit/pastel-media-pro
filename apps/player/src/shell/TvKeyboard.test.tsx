import { useState } from 'react';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { enterSpatialControl, notePadInput, setSpatialState, spatialStateOf, TextInput } from '@pastel-studio/react';
import { fieldOf, TvKeyboard, typeInto } from './TvKeyboard';

/** A page with a search field that React keeps, as the app's are. */
function Page() {
  const [query, setQuery] = useState('he');
  return (
    <>
      <TextInput aria-label="Search" placeholder="Search films" value={query} onChange={(e) => setQuery(e.target.value)} />
      <TextInput aria-label="PIN" type="password" maxLength={4} defaultValue="" />
      <TextInput aria-label="Day" type="date" />
      <output>{query}</output>
      <TvKeyboard />
    </>
  );
}

const field = (name: string) => screen.getByLabelText<HTMLInputElement>(name);
const key = (name: string) => screen.getByRole('dialog', { name: 'Keyboard' }).querySelector<HTMLElement>(`[data-key="${name}"]`)!;
/** OK on a field the arrows stopped on. */
const goInto = (el: HTMLElement) => act(() => enterSpatialControl(el));

afterEach(() => document.documentElement.removeAttribute('data-ps-input'));

describe('TvKeyboard', () => {
  it('comes up for a field that takes the focus by itself while a remote is in use, and not for one the arrows pass', async () => {
    render(<Page />);
    // A keyboard and a mouse: a field with the focus is typed in as always.
    field('PIN').focus();
    await act(() => new Promise((done) => setTimeout(done, 10)));
    expect(screen.queryByRole('dialog')).toBeNull();
    // The arrows of a remote stop on the search field and go on.
    notePadInput();
    field('Search').focus();
    setSpatialState(field('Search'), 'passing');
    await act(() => new Promise((done) => setTimeout(done, 10)));
    expect(screen.queryByRole('dialog')).toBeNull();
    // A dialog opens on its field: it is gone into.
    field('PIN').focus();
    const keyboard = await screen.findByRole('dialog', { name: 'Keyboard' });
    // It is on screen a moment before it has taken the focus: Done is pressed once it has, as a person would.
    // (Pressed sooner, the keyboard took the focus after giving it back, and the test failed now and then.)
    await waitFor(() => expect(keyboard.contains(document.activeElement)).toBe(true));
    // Put away, it stays away: the arrows are on the field now.
    fireEvent.click(key('done'));
    await act(() => new Promise((done) => setTimeout(done, 10)));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(field('PIN'));
  });

  it('comes up when a field is gone into, and what is typed goes into the field at once', () => {
    render(<Page />);
    expect(screen.queryByRole('dialog')).toBeNull();
    field('Search').focus();
    goInto(field('Search'));
    const keyboard = screen.getByRole('dialog', { name: 'Keyboard' });
    expect(keyboard.contains(document.activeElement)).toBe(true);
    expect(keyboard.textContent).toContain('he');
    fireEvent.click(key('a'));
    fireEvent.click(key('t'));
    // React heard it: the page searches as it is typed.
    expect(field('Search').value).toBe('heat');
    expect(screen.getByRole('status').textContent).toBe('heat');
    fireEvent.click(key('backspace'));
    expect(screen.getByRole('status').textContent).toBe('hea');
  });

  it('gives the focus back to the field when it is put away, for the arrows to go on from', () => {
    render(<Page />);
    field('Search').focus();
    goInto(field('Search'));
    fireEvent.click(key('done'));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(field('Search'));
    expect(spatialStateOf(field('Search'))).toBe('passing');
  });

  it('keeps the focus from its field while it is up, and is put away when something else takes it', () => {
    render(<Page />);
    field('Search').focus();
    goInto(field('Search'));
    fireEvent.click(key('w'));
    // A dialog gives its first field the focus a moment after it opens.
    act(() => field('Search').focus());
    expect(document.activeElement).toBe(key('w'));
    // A click on something else of the page.
    act(() => field('Day').focus());
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(field('Day'));
  });

  it('hides what is typed in a password field and keeps to its length', () => {
    render(<Page />);
    field('PIN').focus();
    goInto(field('PIN'));
    for (const digit of ['2', '4', '6', '8', '0']) fireEvent.click(key(digit));
    expect(field('PIN').value).toBe('2468');
    expect(screen.getByRole('dialog', { name: 'Keyboard' }).textContent).not.toContain('2468');
  });

  it('stays away from what is not typed in', () => {
    render(<Page />);
    goInto(field('Day'));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(fieldOf(field('Day'))).toBeNull();
    expect(fieldOf(document.body)).toBeNull();
    const off = document.createElement('input');
    off.disabled = true;
    expect(fieldOf(off)).toBeNull();
    const area = document.createElement('textarea');
    expect(fieldOf(area)).toBe(area);
    typeInto(area, 'two\nlines');
    expect(area.value).toBe('two\nlines');
  });
});
