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
// The dev server shows the test build's own pages (Project status, Logs) in the drawer; they are hidden
// here, so the Figma file shows the drawer as people get it. So is the card of the library's work at the
// bottom right ("Checking your folders"): it comes and goes with the test app's own folders and would lie
// over every screen.
//
// A screen is taken once the pictures on it have arrived (covers come through the bridge a moment late).

/* global document, localStorage, innerWidth, innerHeight -- prepare() and pictures() run in the page */

const nav = (label) => async (page) => {
  await page.getByRole('navigation', { name: 'Main' }).getByRole('button', { name: label, exact: true }).click();
  await page.waitForTimeout(900);
};
/** A view of a page's toolbar card (its segmented control, e.g. "Streaming views" → "Movies"). */
const view = (group, label) => async (page) => {
  await page.getByRole('radiogroup', { name: group }).filter({ visible: true }).getByRole('radio', { name: label, exact: true }).click();
  await page.waitForTimeout(900);
};
const then = (...steps) => async (page) => { for (const step of steps) await step(page); };
const account = (item) => async (page) => {
  await page.getByRole('button', { name: 'Profile 1' }).click();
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
/** A film of the stand-in that has a saga (every third one does) and one file that is there. */
const FILM = 'Film 402327';
/** A series of the stand-in with episodes that are there. */
const SERIES = 'Series 541605';
/** A watchlist of the test library with more than one title. */
const WATCHLIST = 'Friday';

const SCREENS = [
  { name: 'Player · empty' },
  { name: 'Music · albums', steps: nav('Music') },
  { name: 'Music · an album', steps: then(nav('Music'), firstTile) },
  { name: 'Music · songs', steps: music('Songs') },
  { name: 'Music · artists', steps: music('Artists') },
  { name: 'Music · an artist', steps: then(music('Artists'), firstTile) },
  { name: 'Streaming · home', steps: nav('Streaming'), wait: 1500 },
  { name: 'Streaming · movies', steps: streaming('Movies'), wait: 1500 },
  { name: 'Streaming · series', steps: streaming('Series'), wait: 1500 },
  { name: 'Streaming · clips', steps: streaming('Clips'), wait: 1500 },
  { name: 'Streaming · collections', steps: streaming('Collections') },
  { name: 'Streaming · watchlists', steps: streaming('Watchlists') },
  // A film's page come back to from its saga: Back and Forward can both be pressed, the links are under its name
  { name: 'Streaming · a title', steps: then(streaming('Movies'), tile(FILM), lastLink, back), wait: 1500 },
  { name: 'Streaming · a series', steps: then(streaming('Series'), tile(SERIES)), wait: 1500 },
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
  { name: 'Help', steps: async (p) => { await p.getByRole('button', { name: 'Help', exact: true }).click(); await p.waitForTimeout(700); } },
];

export default {
  app: 'Pastel Media Pro',
  url: 'http://localhost:3310/?bridge=1',
  size: { width: 1440, height: 920 },
  /** Runs in the page before the app: the theme the app paints in, its own accent, Streaming shown, no test-build pages. */
  prepare: ({ theme }) => {
    localStorage.setItem('pastelmedia_theme_cache', theme);
    localStorage.setItem('pastelmedia_accent_cache', 'solar-lime');
    localStorage.setItem('pastelmedia_settings', JSON.stringify({ showStreaming: true, startOn: 'player' }));
    const hide = document.createElement('style');
    hide.textContent = '.ps-nav-rail-item[data-key="status"], .ps-nav-rail-item[data-key="logs"], .mp-queue { display: none !important; }';
    document.addEventListener('DOMContentLoaded', () => document.head.append(hide));
  },
  ready: async (page) => {
    await page.locator('.ps-app-shell').waitFor({ timeout: 60_000 });
    await page.waitForTimeout(800);
  },
  screens: SCREENS.map((screen) => ({ ...screen, steps: then(...(screen.steps ? [screen.steps] : []), pictures) })),
};
