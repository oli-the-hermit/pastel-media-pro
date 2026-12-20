import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '../App';
import { reloadSettings } from '../settings';
import { strings } from '../strings';
import { resetHistory } from './history';
import type { LibVideo, Library } from './library';
import { resetSaved } from './saved';

// Four upright videos, the latest added first: Street, Market, Dance, and one whose file is gone.
vi.mock('./library', async (original) => {
  const real = await original<typeof import('./library')>();
  const upright = (id: string, title: string, more: Partial<LibVideo> = {}): LibVideo => ({
    id,
    title,
    year: null,
    season: null,
    episode: null,
    episodeTitle: null,
    fileName: `${title}.mp4`,
    path: `D:/Videos/${title}.mp4`,
    shelf: 'clip',
    width: 1080,
    height: 1920,
    duration: 30,
    addedAt: 1000 - Number(id.slice(1)),
    ...more,
  });
  const library: Library = {
    ...real.EMPTY_LIBRARY,
    roots: ['D:/Videos'],
    movies: [upright('v1', 'Street'), upright('v2', 'Market', { channel: 'Up and down', url: 'https://example.com/w/2' }), upright('v3', 'Dance'), upright('v4', 'Gone', { missing: true })],
    series: [],
  };
  return { ...real, useLibrary: () => library };
});

const section = strings.streaming.views.verticals.label;
const nav = () => screen.getByRole('navigation', { name: strings.nav.label });
const grid = () => screen.getByRole('list', { name: section });
const shown = () => within(grid()).getAllByRole('button').filter((b) => b.classList.contains('ps-title-tile')).map((b) => b.querySelector('.ps-title-tile-title')?.textContent);
const feed = (name: string = section) => screen.getByRole('region', { name: strings.feed.label(name) });
const playing = () => feed().querySelector('.mp-feed-name')?.textContent;
const place = () => feed().querySelector('.mp-feed-count')?.textContent;
const button = (name: string) => within(feed()).getByRole('button', { name });

beforeEach(() => {
  window.localStorage.clear();
  reloadSettings();
  resetSaved();
  resetHistory();
  // jsdom has neither: the feed measures its picture's box, and the browser engine plays an element.
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  HTMLMediaElement.prototype.play = () => Promise.resolve();
  HTMLMediaElement.prototype.pause = () => {};
  HTMLMediaElement.prototype.load = () => {};
});

async function openFeed(title: string) {
  const user = userEvent.setup();
  render(<App />);
  await user.click(within(nav()).getByRole('button', { name: strings.pages.streaming.label }));
  await user.click(screen.getByRole('radio', { name: section }));
  await user.click(within(grid()).getByRole('button', { name: new RegExp(title) }));
  await waitFor(() => expect(playing()).toBe(title));
  return user;
}

describe('The upright videos’ feed', () => {
  it('opens on the video that was clicked; the others are an arrow key, a turn of the wheel or a button away', async () => {
    const user = await openFeed('Market');
    // The one whose file is gone is not in the feed
    expect(place()).toBe(strings.feed.place(2, 3));
    expect(feed().querySelector('.mp-feed-line')?.textContent).toBe('0:30 · Up and down');
    await user.keyboard('{ArrowDown}');
    expect(playing()).toBe('Dance');
    // The last one: nothing comes after it
    expect(button(strings.feed.next).hasAttribute('disabled')).toBe(true);
    await user.keyboard('{PageDown}');
    expect(playing()).toBe('Dance');
    await user.keyboard('{PageUp}');
    expect(playing()).toBe('Market');
    // One turn of the wheel is one video, however many steps it is made of
    fireEvent.wheel(feed(), { deltaY: -120 });
    fireEvent.wheel(feed(), { deltaY: -120 });
    fireEvent.wheel(feed(), { deltaY: 120 });
    expect(playing()).toBe('Street');
    expect(button(strings.feed.previous).hasAttribute('disabled')).toBe(true);
    await user.click(button(strings.feed.next));
    expect(playing()).toBe('Market');
  });

  it('puts its controls away with H, and keeps that; Esc closes it, back on the section it was opened on', async () => {
    const user = await openFeed('Street');
    expect(feed().classList.contains('is-bare')).toBe(false);
    await user.keyboard('h');
    expect(feed().classList.contains('is-bare')).toBe(true);
    expect(window.localStorage.getItem('pastelmedia_feed_bare')).toBe('true');
    // The eye is still there, to bring them back
    await user.click(button(strings.feed.showControls));
    expect(feed().classList.contains('is-bare')).toBe(false);
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('region', { name: strings.feed.label(section) })).toBeNull());
    expect(shown()).toEqual(['Street', 'Market', 'Dance', 'Gone']);
  });

  it('likes a video, and takes one out of the feed at once, with Undo; what was hidden is in the section’s Hidden group', async () => {
    const user = await openFeed('Market');
    await user.click(button(strings.verticals.like));
    expect(button(strings.verticals.unlike).getAttribute('aria-pressed')).toBe('true');
    await user.click(button(strings.feed.hide));
    await waitFor(() => expect(playing()).toBe('Dance'));
    expect(place()).toBe(strings.feed.place(2, 2));
    expect(feed().querySelector('.mp-feed-undo')?.textContent).toContain(strings.feed.hidden);
    await user.click(button(strings.feed.undo));
    await waitFor(() => expect(playing()).toBe('Market'));
    expect(place()).toBe(strings.feed.place(2, 3));
    expect(feed().querySelector('.mp-feed-undo')).toBeNull();
    // Hidden for good, then back on the section
    await user.click(button(strings.feed.hide));
    await waitFor(() => expect(playing()).toBe('Dance'));
    await user.click(button(strings.feed.close));
    await waitFor(() => expect(shown()).toEqual(['Street', 'Dance', 'Gone']));
    const groups = screen.getByRole('radiogroup', { name: strings.verticals.groupsLabel });
    await user.click(within(groups).getByRole('radio', { name: strings.verticals.groups.hidden }));
    expect(shown()).toEqual(['Market']);
    // Opened from there, the feed is of that group, and its button shows the video again
    await user.click(within(grid()).getByRole('button', { name: /Market/ }));
    const hidden = strings.feed.of(section, strings.verticals.groups.hidden);
    await waitFor(() => expect(feed(hidden)).toBeTruthy());
    await user.click(within(feed(hidden)).getByRole('button', { name: strings.feed.showAgain }));
    expect(within(feed(hidden)).getByRole('button', { name: strings.feed.hide }).getAttribute('aria-pressed')).not.toBe('true');
  });

  it('has a menu with the link of a video from the web, and whether each video plays again when it ends', async () => {
    const user = await openFeed('Market');
    await user.click(button(strings.feed.more('Market')));
    expect(screen.getByRole('menuitem', { name: strings.clips.copyLink })).toBeTruthy();
    const loop = screen.getByRole('menuitemcheckbox', { name: strings.feed.loop });
    expect(loop.getAttribute('aria-checked')).toBe('true');
    await user.click(loop);
    expect(window.localStorage.getItem('pastelmedia_feed_loop')).toBe('false');
  });

  it('is where a liked video opens from the Library, among the other liked ones', async () => {
    const user = await openFeed('Dance');
    await user.click(button(strings.verticals.like));
    await user.click(button(strings.feed.close));
    await user.click(within(nav()).getByRole('button', { name: strings.pages.playlists.label }));
    await user.click(screen.getByRole('radio', { name: strings.mine.sections.saved }));
    await user.click(screen.getByRole('radio', { name: strings.mine.saved.videos }));
    await user.click(within(screen.getByRole('list', { name: strings.mine.saved.videos })).getByRole('button', { name: /Dance/ }));
    await waitFor(() => expect(feed(strings.mine.saved.videos)).toBeTruthy());
    expect(feed(strings.mine.saved.videos).querySelector('.mp-feed-count')?.textContent).toBe(strings.feed.place(1, 1));
  });
});
