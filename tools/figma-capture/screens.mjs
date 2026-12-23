// Media Pro's screens for the design system's Figma capture (pastel-studio-theme/tools/figma-capture).
// The app must be running in the browser through the bridge, with the stand-in for the online
// services (the `bridge-online` entry of .claude/launch.json: http://localhost:3310/?bridge=1).
// Each screen opens the app in a fresh headless page, in the dark and then the light theme, and
// clicks its way to the screen.
//
//   node ../pastel-studio-theme/tools/figma-capture/capture.mjs --screens=tools/figma-capture/screens.mjs
//
// The library shown is the test app's own: Streaming's titles are the stand-in's made-up ones, but Music
// shows the albums of the test media (media_to_test), real covers and names, which end up in the Figma file.
//
// The card of the library's work at the bottom right ("Checking your folders") is hidden here: it comes and
// goes with the test app's own folders and would lie over every screen. So are the short messages ("Checked: 26 updated").
//
// A screen is taken once the pictures on it have arrived (covers come through the bridge a moment late).

/* global document, localStorage, innerWidth, innerHeight -- prepare() and pictures() run in the page */

const nav = (label) => async (page) => {
  await page.getByRole('navigation', { name: 'Main' }).getByRole('button', { name: label, exact: true }).click();
  await page.waitForTimeout(900);
};
/** A view of a page's segmented control ("Streaming views" → "Movies", which stands in the top bar). */
const view = (group, label) => async (page) => {
  await page.getByRole('radiogroup', { name: group }).filter({ visible: true }).getByRole('radio', { name: label, exact: true }).click();
  await page.waitForTimeout(900);
};
const then = (...steps) => async (page) => { for (const step of steps) await step(page); };
const account = (item) => async (page) => {
  await page.getByRole('button', { name: 'Profile 1' }).click();
  await page.waitForTimeout(400);
  await page.getByRole('menuitem', { name: item, exact: true }).click();
  await page.waitForTimeout(700);
};
/** The first tile of the page shown. Not for Streaming's home: its first tile continues a video. */
const firstTile = async (page) => {
  await page.locator('main .ps-title-tile:visible').first().click(); // pages stay mounted when hidden
  await page.waitForTimeout(1200);
};
/** The tile of that name, or the first one when the test library no longer has it. */
const tile = (name) => async (page) => {
  const named = page.locator('main .ps-title-tile:visible').filter({ hasText: name });
  await (await named.count() ? named : page.locator('main .ps-title-tile:visible')).first().click();
  await page.waitForTimeout(1200);
};
/** A button by its name, among what is shown (the last one: a menu's or a dialog's own lie over the page's). */
const press = (name) => async (page) => {
  await page.getByRole('button', { name, exact: true }).filter({ visible: true }).last().click();
  await page.waitForTimeout(700);
};
const item = (name) => async (page) => {
  await page.getByRole('menuitem', { name, exact: true }).click();
  await page.waitForTimeout(900);
};
/** A song's ⋮, in the list shown. */
const songMenu = async (page) => {
  await page.locator('main .ps-track-list-row:visible').first().hover();
  await page.getByRole('button', { name: /^More actions for / }).filter({ visible: true }).first().click();
  await page.waitForTimeout(500);
};
/**
 * The feed's picture is drawn by the engine behind the page, where nothing can read it: the first video's own
 * still, taken from its tile, stands in its place. `controls` keeps what goes away when the mouse rests.
 */
const still = async (page) => {
  await page.evaluate(() => {
    const shown = [...document.querySelectorAll('main .ps-title-tile img')].filter((img) => img.checkVisibility() && img.naturalWidth);
    const style = document.createElement('style');
    style.textContent = `.mp-feed { background: #000 !important; box-shadow: none !important; }
      .mp-feed-hole { background: #000 ${shown[0] ? `url("${shown[0].currentSrc}") 50% 50% / cover no-repeat` : ''} !important; box-shadow: none !important; }`;
    document.head.append(style);
  });
};
const controls = async (page) => {
  await page.waitForTimeout(1500);
  await page.addStyleTag({ content: '.mp-feed-chrome { opacity: 1 !important; visibility: visible !important; }' });
};
/** Rolls the page down to a heading of it. */
const to = (heading) => async (page) => {
  await page.getByRole('heading', { name: heading, exact: true }).filter({ visible: true }).first().evaluate((h) => h.scrollIntoView({ block: 'start' }));
  await page.waitForTimeout(700);
};
/** On a title's page: the last of the links under its name (its saga, when it has one). */
const lastLink = async (page) => {
  await page.getByRole('navigation', { name: 'Where it belongs' }).filter({ visible: true }).getByRole('button').last().click();
  await page.waitForTimeout(1200);
};
/** On a title's page: the first name among its facts (the director). */
const firstName = async (page) => {
  await page.locator('main dd button:visible').first().click();
  await page.waitForTimeout(1200);
};
/** Back, as Esc and a controller's B press it. */
const back = async (page) => {
  await page.locator('[data-back]:visible').first().click();
  await page.waitForTimeout(1200);
};
/**
 * Takes the pointer off the tile it last pressed (a tile under the pointer shows its Play button), then waits for
 * the pictures on the screen (not the ones further down, which load when scrolled to).
 */
const pictures = async (page) => {
  await page.mouse.move(1, 1);
  await page.waitForFunction(() => [...document.querySelectorAll('img')].every((img) => {
    const r = img.getBoundingClientRect();
    const shown = r.width > 0 && r.bottom > 0 && r.top < innerHeight && r.right > 0 && r.left < innerWidth;
    return !shown || img.complete;
  }), null, { timeout: 12_000 }).catch(() => {});
};

const music = (label) => then(nav('Music'), view('Music views', label));
const streaming = (label) => then(nav('Streaming'), view('Streaming views', label));
const library = (label) => then(nav('Library'), view('Library sections', label));
/** The shelf shown as a grid, from its View button. */
const GRID = async (page) => {
  await press('View')(page);
  await page.getByRole('radio', { name: 'Grid', exact: true }).filter({ visible: true }).click();
  await page.keyboard.press('Escape');
  await page.waitForTimeout(900);
};
const genre = async (page) => {
  await page.locator('main .ps-category-tile:visible').first().click();
  await page.waitForTimeout(1200);
};
const search = (words) => async (page) => {
  await page.getByRole('combobox').filter({ visible: true }).first().fill(words);
  await page.waitForTimeout(900);
};
const bell = async (page) => {
  await page.getByRole('button', { name: /^Notifications/ }).first().click();
  await page.waitForTimeout(700);
};
/** A film of the stand-in that has a saga (every third one does) and one file that is there. */
const FILM = 'Film 402327';
/** A series of the stand-in with episodes that are there. */
const SERIES = 'Series 541605';
/** A watchlist of the test library with more than one title. */
const WATCHLIST = 'Friday';
/** An album of three discs, and one with an artist's page of more than one album (generated tones). */
const DISCS = 'The Long Way Home';
const album = then(nav('Music'), view('Music views', 'Albums'), tile(DISCS));

const SCREENS = [
  { name: 'Player · empty' },
  { name: 'Music · albums', steps: music('Albums') },
  { name: 'Music · an album', steps: album },
  { name: 'Music · an album, its gear', steps: then(album, press('Edit')) },
  { name: 'Music · an album, Edit details', steps: then(album, press('Edit'), item('Edit details…')) },
  { name: 'Music · an album, find it online', steps: then(album, press('Find this album online')) },
  { name: 'Music · songs', steps: music('Songs') },
  { name: 'Music · a song, its menu', steps: then(album, songMenu) },
  { name: 'Music · a song, Edit details', steps: then(album, songMenu, item('Edit details…')) },
  { name: 'Music · artists', steps: music('Artists') },
  { name: 'Music · an artist', steps: then(music('Artists'), tile('Orla Finch')) },
  { name: 'Music · an artist, Edit details', steps: then(music('Artists'), tile('Orla Finch'), press('Edit details…')) },
  { name: 'Streaming · home', steps: nav('Streaming'), wait: 1500 },
  { name: 'Streaming · movies', steps: streaming('Movies'), wait: 1500 },
  { name: 'Streaming · movies, further down', steps: then(streaming('Movies'), to('Top rated')), wait: 1500 },
  { name: 'Streaming · movies, View', steps: then(streaming('Movies'), press('View')), wait: 1500 },
  { name: 'Streaming · movies as a grid', steps: then(streaming('Movies'), GRID), wait: 1500 },
  { name: 'Streaming · movies, Filters', steps: then(streaming('Movies'), GRID, press('Filters')), wait: 1500 },
  { name: 'Streaming · a genre', steps: then(streaming('Movies'), genre), wait: 1500 },
  { name: 'Streaming · search', steps: then(streaming('Home'), search('film')), wait: 1500 },
  { name: 'Streaming · series', steps: streaming('Series'), wait: 1500 },
  { name: 'Streaming · clips', steps: streaming('Clips'), wait: 1500 },
  { name: 'Streaming · verticals', steps: streaming('Verticals'), wait: 1500 },
  { name: 'Streaming · the feed', steps: then(streaming('Verticals'), still, press('Play all'), controls), wait: 1500 },
  { name: 'Notifications', steps: then(nav('Streaming'), bell), wait: 1500 },
  { name: 'Streaming · collections', steps: streaming('Collections') },
  { name: 'Streaming · watchlists', steps: streaming('Watchlists') },
  // A film's page come back to from its saga: Back and Forward can both be pressed, the links are under its name
  { name: 'Streaming · a title', steps: then(streaming('Movies'), tile(FILM), lastLink, back), wait: 1500 },
  { name: 'Streaming · a series', steps: then(streaming('Series'), GRID, tile(SERIES)), wait: 1500 },
  { name: 'Streaming · a saga', steps: then(streaming('Movies'), tile(FILM), lastLink), wait: 1500 },
  { name: 'Streaming · someone', steps: then(streaming('Movies'), tile(FILM), firstName), wait: 1500 },
  { name: 'Streaming · a collection', steps: then(streaming('Collections'), firstTile), wait: 1500 },
  { name: 'Streaming · a watchlist', steps: then(streaming('Watchlists'), tile(WATCHLIST)), wait: 1500 },
  { name: 'Library · overview', steps: nav('Library') },
  { name: 'Library · labels', steps: library('Labels') },
  { name: 'Library · playlists', steps: library('Playlists') },
  { name: 'Library · saved', steps: library('Saved') },
  { name: 'Library · history', steps: library('History') },
  { name: 'Subtitles', steps: nav('Subtitles') },
  { name: 'Settings', steps: account('Settings') },
  { name: 'Appearance', steps: account('Appearance') },
  { name: 'Help', steps: account('Help') },
];

export default {
  app: 'Pastel Media Pro',
  url: 'http://localhost:3310/?bridge=1',
  size: { width: 1440, height: 920 },
  /** Runs in the page before the app: the theme the app paints in, its own accent, Streaming shown, no card of the library's work. */
  prepare: ({ theme }) => {
    localStorage.setItem('pastelmedia_theme_cache', theme);
    localStorage.setItem('pastelmedia_accent_cache', 'solar-lime');
    localStorage.setItem('pastelmedia_settings', JSON.stringify({ showStreaming: true, startOn: 'player' }));
    const hide = document.createElement('style');
    hide.textContent = '.mp-queue, .ps-toast-region { display: none !important; }';
    document.addEventListener('DOMContentLoaded', () => document.head.append(hide));
  },
  ready: async (page) => {
    await page.locator('.ps-app-shell').waitFor({ timeout: 60_000 });
    await page.waitForTimeout(800);
  },
  screens: SCREENS.map((screen) => ({ ...screen, steps: then(...(screen.steps ? [screen.steps] : []), pictures) })),
};
