import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it } from 'vitest';
import { strings } from '../strings';
import { recordPlay, resetHistory } from './history';
import { EMPTY_LIBRARY, type LibTrack, type LibVideo, type Library } from './library';
import { LibraryPage } from './LibraryPage';
import { PlaybackProvider } from './playback';
import { resetOrganise, setLabel } from './organise';
import { OrganiseDialogs } from './OrganiseDialogs';
import { PlaylistDialogs } from './PlaylistActions';
import { StreamingPage } from './StreamingPage';
import { resetPlaylists } from './playlists';
import { albumKey, resetSaved, setSaved } from './saved';
import { WatchlistDialogs } from './WatchlistActions';
import { createWatchlist, resetWatchlists, type Watchlist } from './watchlists';

const video = (id: string, title: string, more: Partial<LibVideo> = {}): LibVideo => ({
  id, title, year: null, season: null, episode: null, episodeTitle: null, fileName: `${title}.mkv`, path: `D:/Videos/${title}${more.episode ?? ''}.mkv`, duration: 6000, ...more,
});
const heat = video('v1', 'Heat', { year: 1995 });
const ronin = video('v2', 'Ronin', { year: 1998, versions: [] });
const episodes = [1, 2].map((n) => video(`v${10 + n}`, 'Dark', { season: 1, episode: n, episodeTitle: `Part ${n}` }));
const song: LibTrack = { id: 't1', title: 'Low Tide', artist: 'Marta Vey', album: 'Low Tide', number: 1, disc: null, year: null, duration: 200, path: 'D:/Music/1.mp3', unplayable: false, addedAt: 5 };
const LIBRARY: Library = {
  ...EMPTY_LIBRARY,
  roots: ['D:/Videos'],
  movies: [heat, ronin],
  series: [{ id: 's0', key: 'dark', title: 'Dark', episodes }],
  tracks: [song],
  albums: [{ id: 'a0', title: 'Low Tide', artist: 'Marta Vey', year: null, trackIds: ['t1'] }],
};

/** The Library, or Streaming, which has the person's collections and watchlists since 2026-12-09. */
function open(page: 'library' | 'streaming' = 'library') {
  const user = userEvent.setup();
  render(
    <PlaybackProvider greet={false}>
      <PlaylistDialogs>
        <WatchlistDialogs>
          <OrganiseDialogs>
            {page === 'library' ? <LibraryPage library={LIBRARY} /> : <StreamingPage library={LIBRARY} />}
          </OrganiseDialogs>
        </WatchlistDialogs>
      </PlaylistDialogs>
    </PlaybackProvider>,
  );
  return user;
}
type User = ReturnType<typeof open>;
const section = (user: User, name: keyof typeof strings.mine.sections) => user.click(screen.getByRole('radio', { name: strings.mine.sections[name] }));
const onStreaming = (user: User, name: 'collections' | 'watchlists') => user.click(screen.getByRole('radio', { name: strings.streaming.views[name].label }));
const stored = () => JSON.parse(window.localStorage.getItem('pastelmedia_watchlists') ?? '[]') as Watchlist[];
const rows = () => screen.getAllByRole('listitem').map((r) => r.querySelector('.ps-list-row-title')?.textContent);
/** A tile's menu is made once the pointer reaches the tile. */
const menu = async (user: User, of: string, pick: string) => {
  const tile = Array.from(document.querySelectorAll<HTMLElement>('.ps-title-tile')).find((t) => t.querySelector('.ps-title-tile-title')?.textContent === of);
  if (tile) await user.hover(tile);
  await user.click(screen.getByRole('button', { name: strings.videos.episodeMenu(of) }));
  await user.click(screen.getByRole('menuitem', { name: pick }));
};

beforeEach(() => {
  window.localStorage.clear();
  resetHistory();
  resetSaved();
  resetOrganise();
  resetPlaylists();
  resetWatchlists();
});

describe('The Library', () => {
  it('starts empty, with no watchlists or collections of its own (they are on Streaming)', () => {
    open();
    expect(screen.getByText(strings.pages.playlists.empty)).toBeTruthy();
    expect(screen.queryByRole('radio', { name: 'Watchlists' })).toBeNull();
    expect(screen.queryByRole('radio', { name: 'Collections' })).toBeNull();
  });

  it('makes a watchlist on Streaming, from its dialog', async () => {
    const user = open('streaming');
    await onStreaming(user, 'watchlists');
    expect(screen.getByText(strings.watchlists.none)).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.watchlists.new }));
    await user.type(within(screen.getByRole('dialog')).getByRole('textbox', { name: strings.playlists.name }), 'Friday horror');
    await user.click(screen.getByRole('button', { name: strings.playlists.create }));
    expect(await screen.findByRole('button', { name: /Friday horror/ })).toBeTruthy();
    expect(stored().map((w) => w.name)).toEqual(['Friday horror']);
  });

  it('holds films and series in a watchlist: found, moved and taken out', async () => {
    await createWatchlist('Night', '', [{ kind: 'film', key: 'v1' }, { kind: 'film', key: 'v99' }]);
    const user = open('streaming');
    await onStreaming(user, 'watchlists');
    await user.click(screen.getByRole('button', { name: /Night/ }));
    // What the library does not have right now is not shown, and stays in the list
    expect(rows()).toEqual(['Heat']);
    await user.type(screen.getByPlaceholderText(strings.watchlists.add), 'dar');
    await user.click(screen.getByRole('option', { name: /Dark/ }));
    expect(rows()).toEqual(['Heat', 'Dark']);
    await menu(user, 'Dark', strings.watchlists.up);
    expect(rows()).toEqual(['Dark', 'Heat']);
    expect(stored()[0].items.map((i) => i.key)).toEqual(['dark', 'v1', 'v99']);
    await menu(user, 'Heat', strings.watchlists.remove);
    expect(rows()).toEqual(['Dark']);
  });

  it('shows what was saved, and opens it here', async () => {
    await setSaved('film', 'v2', true);
    await setSaved('series', 'dark', true);
    await setSaved('album', albumKey(LIBRARY.albums[0]), true);
    await setSaved('song', 't1', true);
    const user = open();
    expect(screen.getByRole('region', { name: strings.mine.savedTitles })).toBeTruthy();
    await section(user, 'saved');
    await user.click(screen.getByRole('radio', { name: strings.mine.saved.albums }));
    expect(screen.getByRole('button', { name: /Low Tide/ })).toBeTruthy();
    await user.click(screen.getByRole('radio', { name: strings.mine.saved.songs }));
    expect(screen.getByText('Marta Vey')).toBeTruthy();
    await user.click(screen.getByRole('radio', { name: strings.mine.saved.titles }));
    await user.click(screen.getByRole('button', { name: /Ronin/ }));
    expect(screen.getByRole('heading', { name: 'Ronin' })).toBeTruthy();
    // Its page knows it is saved, and Back returns here
    expect(screen.getByRole('button', { name: strings.mine.unsave, pressed: true })).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.pages.playlists.label }));
    expect(screen.getByRole('radio', { name: strings.mine.saved.titles, checked: true })).toBeTruthy();
    // With the focus on the tile that was opened
    expect(document.activeElement).toBe(screen.getByRole('button', { name: /^Ronin/ }));
  });

  it('gives the focus back to its own tile when another tab, not on show, has a tile of the same title', async () => {
    await setSaved('film', 'v2', true);
    const user = userEvent.setup();
    // As the app keeps its tabs: Streaming is drawn too, and its Home has the same row of saved titles
    render(
      <PlaybackProvider greet={false}>
        <section data-testid="streaming">
          <StreamingPage library={LIBRARY} />
        </section>
        <section data-testid="library">
          <PlaylistDialogs>
            <WatchlistDialogs>
              <LibraryPage library={LIBRARY} />
            </WatchlistDialogs>
          </PlaylistDialogs>
        </section>
      </PlaybackProvider>,
    );
    const mine = within(screen.getByTestId('library'));
    const tile = () => within(mine.getByRole('region', { name: strings.mine.savedTitles })).getByRole('button', { name: /^Ronin/ });
    expect(within(screen.getByTestId('streaming')).getByRole('region', { name: strings.streaming.home.saved })).toBeTruthy();
    await user.click(tile());
    await user.click(mine.getByRole('button', { name: strings.pages.playlists.label }));
    expect(document.activeElement).toBe(tile());
  });

  it('has the person’s collections on Streaming: made, opened, pinned, renamed and deleted there', async () => {
    const user = open('streaming');
    await onStreaming(user, 'collections');
    // None yet: what they are, and the way to make one
    expect(screen.getByText(strings.organise.noCollections)).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.organise.newCollection }));
    await user.type(within(screen.getByRole('dialog', { name: strings.organise.newCollection })).getByRole('textbox'), 'Rainy day');
    await user.click(screen.getByRole('button', { name: strings.playlists.create }));
    const tile = await screen.findByRole('button', { name: /^Rainy day/ });
    expect(tile.textContent).toContain(strings.videos.titles(0));

    // Its page: empty, then pinned and renamed from the menu beside its name
    await user.click(tile);
    expect(screen.getByText(strings.organise.emptyCollection)).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.organise.menuOf('Rainy day') }));
    await user.click(screen.getByRole('menuitem', { name: strings.organise.pin }));
    expect(await screen.findByText(new RegExp(strings.organise.pinned))).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.organise.menuOf('Rainy day') }));
    await user.click(screen.getByRole('menuitem', { name: strings.organise.rename }));
    const name = within(screen.getByRole('dialog', { name: strings.organise.renameCollection })).getByRole('textbox');
    await user.clear(name);
    await user.type(name, 'Rainy days');
    await user.click(screen.getByRole('button', { name: strings.playlists.save }));
    expect(await screen.findByRole('heading', { name: 'Rainy days' })).toBeTruthy();
    // Deleted: its page closes, and the section says there is none
    await user.click(screen.getByRole('button', { name: strings.organise.menuOf('Rainy days') }));
    await user.click(screen.getByRole('menuitem', { name: strings.organise.delete }));
    await user.click(within(screen.getByRole('dialog', { name: strings.organise.deleteCollection })).getByRole('button', { name: /delete/i }));
    expect(await screen.findByText(strings.organise.noCollections)).toBeTruthy();
  });

  it('has the person’s labels, each with the film and the series that have it', async () => {
    await setLabel([{ video: heat }, { series: LIBRARY.series[0] }], 'noir', true);
    const user = open();
    await section(user, 'labels');
    const label = screen.getByRole('button', { name: /^noir/ });
    expect(label.textContent).toContain(strings.videos.titles(2));
    await user.click(label);
    expect(screen.getByRole('heading', { name: 'noir' })).toBeTruthy();
    expect(within(screen.getByRole('region', { name: strings.streaming.kinds.film })).getByRole('button', { name: /^Heat/ })).toBeTruthy();
    expect(within(screen.getByRole('region', { name: strings.streaming.kinds.series })).getByRole('button', { name: /^Dark/ })).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.pages.playlists.label }));
    expect(document.activeElement).toBe(screen.getByRole('button', { name: /^noir/ }));
  });

  it('has Continue watching, where a title can be put away until it is watched again', async () => {
    recordPlay(heat.path, 600, 6000, false, true);
    recordPlay(episodes[0].path, 700, 6000, false, true);
    const user = open();
    await section(user, 'history');
    const tiles = () => Array.from(screen.getByRole('list', { name: strings.mine.history.continuing }).querySelectorAll('.ps-title-tile-title'), (t) => t.textContent);
    expect(tiles().sort()).toEqual(['Dark', 'Heat']);
    await menu(user, 'Heat', strings.mine.hide);
    expect(tiles()).toEqual(['Dark']);
    await menu(user, 'Dark', strings.mine.markWatched);
    // The next episode is what the series goes on with
    expect(tiles()).toEqual(['Dark']);
    expect(screen.getByText('S1 E2')).toBeTruthy();
  });

  it('lists what was watched and listened to by day, and forgets it', async () => {
    recordPlay(heat.path, 5990, 6000, true, true);
    recordPlay(song.path, 10, 200, false, true);
    const user = open();
    await section(user, 'history');
    await user.click(screen.getByRole('radio', { name: strings.mine.history.videos }));
    expect(screen.getByRole('heading', { name: strings.mine.today })).toBeTruthy();
    expect(rows()).toEqual(['Heat']);
    await user.click(screen.getByRole('radio', { name: strings.mine.history.songs }));
    expect(rows()).toEqual(['Low Tide']);
    await menu(user, 'Low Tide', strings.mine.forget);
    expect(screen.getByText(strings.mine.noHeard)).toBeTruthy();
    await user.click(screen.getByRole('button', { name: strings.mine.clear }));
    await user.click(within(screen.getByRole('dialog')).getAllByRole('button').at(-1)!);
    await user.click(screen.getByRole('radio', { name: strings.mine.history.videos }));
    expect(await screen.findByText(strings.mine.noWatched)).toBeTruthy();
  });

  it('keeps the focus in its sections while they are gone through with the arrow keys, Playlists too', async () => {
    const user = open();
    const section = (name: string) => screen.getByRole('radio', { name });
    section(strings.mine.sections.labels).focus();
    // Playlists is drawn by another page, which draws the sections anew.
    await user.keyboard('{ArrowRight}');
    expect(section(strings.mine.sections.playlists).getAttribute('aria-checked')).toBe('true');
    expect(document.activeElement).toBe(section(strings.mine.sections.playlists));
    await user.keyboard('{ArrowRight}');
    expect(document.activeElement).toBe(section(strings.mine.sections.saved));
    await user.keyboard('{ArrowLeft}{ArrowLeft}');
    expect(document.activeElement).toBe(section(strings.mine.sections.labels));
  });
});
