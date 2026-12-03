import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '../App';
import { reloadSettings } from '../settings';
import { strings } from '../strings';
import type { LibVideo, Library } from './library';

// A library with one film and one series, in place of the one read from the desktop app.
vi.mock('./library', async (original) => {
  const real = await original<typeof import('./library')>();
  const video = (id: string, title: string, more: Partial<LibVideo> = {}): LibVideo => ({
    id,
    title,
    year: null,
    season: null,
    episode: null,
    episodeTitle: null,
    fileName: `${title}.mkv`,
    path: `D:/Videos/${title}.mkv`,
    ...more,
  });
  const library: Library = {
    ...real.EMPTY_LIBRARY,
    roots: ['D:/Videos'],
    movies: [
      video('m1', 'Heat', { year: 1995 }),
      // A film on two discs: one title, its first file with both as its parts
      video('m2', 'Stalker', {
        path: 'D:/Videos/Stalker CD1.avi',
        duration: 8000,
        parts: [1, 2].map((n) => ({ id: `p${n}`, path: `D:/Videos/Stalker CD${n}.avi`, fileName: `Stalker CD${n}.avi`, duration: 4000, size: 1, missing: false })),
      }),
    ],
    series: [{ id: 's1', title: 'Dark', episodes: [video('e1', 'Dark', { season: 1, episode: 1, episodeTitle: 'Secrets' })] }],
  };
  return { ...real, useLibrary: () => library };
});

const heading = () => screen.getByRole('heading', { level: 1 }).textContent;
const nav = () => screen.getByRole('navigation', { name: strings.nav.label });
const player = () => document.querySelector<HTMLElement>('.ps-video-player');

beforeEach(() => {
  reloadSettings();
  // jsdom has neither: the video view measures its picture's box, and the browser engine plays an element.
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  HTMLMediaElement.prototype.play = () => Promise.resolve();
  HTMLMediaElement.prototype.pause = () => {};
  HTMLMediaElement.prototype.load = () => {};
});

async function openStreaming(view: 'movies' | 'series') {
  const user = userEvent.setup();
  render(<App />);
  await user.click(within(nav()).getByRole('button', { name: strings.pages.streaming.label }));
  await user.click(screen.getByRole('radio', { name: strings.streaming.views[view].label }));
  return user;
}

describe('The video’s Back button', () => {
  it('returns to the film’s title page it was played from', async () => {
    const user = await openStreaming('movies');
    await user.click(screen.getByText('Heat'));
    await user.click(screen.getByRole('button', { name: strings.videos.play }));
    expect(heading()).toBe(strings.pages.player.label);
    expect(player()).toBeTruthy();

    await user.click(within(player()!).getByRole('button', { name: 'Back' }));
    expect(player()).toBeNull();
    expect(heading()).toBe(strings.pages.streaming.label);
    // The same title page, still open, with its way back to the films.
    expect(screen.getByRole('heading', { name: 'Heat' })).toBeTruthy();
    expect(screen.getByRole('button', { name: strings.videos.allMovies })).toBeTruthy();
  });

  it('returns to the episode’s page it was played from, and from there to its series', async () => {
    const user = await openStreaming('series');
    await user.click(screen.getByText('Dark'));
    // A click on an episode opens its own page; Play is there
    await user.click(screen.getByText(strings.videos.episodeRow(1, 'Secrets')));
    expect(heading()).toBe(strings.pages.streaming.label);
    await user.click(screen.getByRole('button', { name: strings.videos.play }));
    expect(heading()).toBe(strings.pages.player.label);

    await user.click(within(player()!).getByRole('button', { name: 'Back' }));
    expect(heading()).toBe(strings.pages.streaming.label);
    expect(screen.getByRole('heading', { name: 'Secrets' })).toBeTruthy();
    await user.click(screen.getByRole('button', { name: 'Dark' }));
    expect(screen.getByRole('button', { name: strings.videos.allSeries })).toBeTruthy();
    expect(screen.getByText(strings.videos.episodeRow(1, 'Secrets'))).toBeTruthy();
  });

  it('plays a film in several files part by part, and comes back to its one page', async () => {
    const user = await openStreaming('movies');
    await user.click(screen.getByText('Stalker'));
    expect(screen.getByText(new RegExp(strings.videos.parts(2)))).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.videos.play }));
    // Never played: its first part, named as the film
    expect(await within(player()!).findByText(strings.videos.partOf(1, 2))).toBeTruthy();
    expect(within(player()!).getByText('Stalker')).toBeTruthy();
    // Next is the film's next part; after the last there is none
    await user.click(within(player()!).getByRole('button', { name: 'Next' }));
    expect(await within(player()!).findByText(strings.videos.partOf(2, 2))).toBeTruthy();
    expect(within(player()!).queryByRole('button', { name: 'Next' })).toBeNull();
    // From its second part there is a way back to the one before
    await user.click(within(player()!).getByRole('button', { name: strings.videos.previousPart }));
    expect(await within(player()!).findByText(strings.videos.partOf(1, 2))).toBeTruthy();
    expect(within(player()!).queryByRole('button', { name: strings.videos.previousPart })).toBeNull();

    await user.click(within(player()!).getByRole('button', { name: 'Back' }));
    expect(screen.getByRole('heading', { name: 'Stalker' })).toBeTruthy();
  });

  it('stays on the page picked in the drawer when the video is left that way', async () => {
    const user = await openStreaming('movies');
    await user.click(screen.getByText('Heat'));
    await user.click(screen.getByRole('button', { name: strings.videos.play }));
    await user.click(within(nav()).getByRole('button', { name: strings.pages.music.label }));
    expect(player()).toBeNull();
    expect(heading()).toBe(strings.pages.music.label);
  });

  it('fills the page and waits solid, with nothing see-through, until the picture is up', async () => {
    const user = await openStreaming('movies');
    await user.click(screen.getByText('Heat'));
    await user.click(screen.getByRole('button', { name: strings.videos.play }));
    expect(player()!.className).toContain('ps-video-player--fill');
    expect(document.querySelector('.mp-video')!.className).not.toContain('has-picture');
    expect(document.documentElement.classList.contains('mp-video-on')).toBe(false);
    expect(document.querySelector('.ps-app-shell')!.getAttribute('data-surface')).toBe('solid');
  });
});

describe('Esc and Backspace', () => {
  const page = (name: string) => screen.queryByRole('heading', { name });

  it('go back from a title’s page to the shelf, with the focus on its tile, and do nothing with no page open', async () => {
    const user = await openStreaming('movies');
    await user.click(screen.getByText('Heat'));
    expect(page('Heat')).toBeTruthy();
    await user.keyboard('{Escape}');
    expect(page('Heat')).toBeNull();
    expect(document.activeElement?.textContent).toContain('Heat');
    // Nothing is open over the shelf: the keys are left alone.
    await user.keyboard('{Escape}{Backspace}');
    expect(heading()).toBe(strings.pages.streaming.label);
    expect(screen.getByRole('radio', { name: strings.streaming.views.movies.label }).getAttribute('aria-checked')).toBe('true');
    // The tile has the focus: Enter opens it again, and Backspace goes back as Esc does.
    await user.keyboard('{Enter}');
    expect(page('Heat')).toBeTruthy();
    await user.keyboard('{Backspace}');
    expect(page('Heat')).toBeNull();
    expect(document.activeElement?.textContent).toContain('Heat');
  });

  it('go from an episode’s page to its series, as its Back button does, then to the shelf', async () => {
    const user = await openStreaming('series');
    await user.click(screen.getByText('Dark'));
    await user.click(screen.getByText(strings.videos.episodeRow(1, 'Secrets')));
    expect(page('Secrets')).toBeTruthy();
    await user.keyboard('{Escape}');
    expect(page('Secrets')).toBeNull();
    expect(screen.getByRole('button', { name: strings.videos.allSeries })).toBeTruthy();
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('button', { name: strings.videos.allSeries })).toBeNull();
  });

  it('leave the video as its Back button does, and the focus goes back to what played it', async () => {
    const user = await openStreaming('movies');
    await user.click(screen.getByText('Heat'));
    await user.click(screen.getByRole('button', { name: strings.videos.play }));
    expect(player()).toBeTruthy();
    await user.keyboard('{Escape}');
    expect(player()).toBeNull();
    expect(heading()).toBe(strings.pages.streaming.label);
    // The film's page is still open, and one more Esc leaves that.
    expect(page('Heat')).toBeTruthy();
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: strings.videos.play })));
    await user.keyboard('{Escape}');
    expect(page('Heat')).toBeNull();
  });

  it('close the list of episodes before they leave the video', async () => {
    const user = await openStreaming('series');
    await user.click(screen.getByText('Dark'));
    await user.click(screen.getByText(strings.videos.episodeRow(1, 'Secrets')));
    await user.click(screen.getByRole('button', { name: strings.videos.play }));
    const episodes = () => within(player()!).getByRole('button', { name: strings.watch.episodes });
    await user.click(episodes());
    expect(episodes().getAttribute('aria-pressed')).toBe('true');
    await user.keyboard('{Backspace}');
    expect(player()).toBeTruthy();
    expect(episodes().getAttribute('aria-pressed')).toBe('false');
    await user.keyboard('{Backspace}');
    expect(player()).toBeNull();
    expect(page('Secrets')).toBeTruthy();
  });

  it('are not Back while typing: a slash goes to the search field, and Backspace there deletes', async () => {
    const user = await openStreaming('movies');
    await user.click(screen.getByText('Heat'));
    await user.keyboard('{Escape}');
    await user.keyboard('/');
    const search = screen.getByPlaceholderText(strings.streaming.search) as HTMLInputElement;
    expect(document.activeElement).toBe(search);
    expect(search.value).toBe('');
    await user.keyboard('he/{Backspace}');
    expect(search.value).toBe('he');
    expect(heading()).toBe(strings.pages.streaming.label);
  });
});
