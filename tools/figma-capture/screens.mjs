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
// here, so the Figma file shows the drawer as people get it.

/* global document, localStorage -- prepare() runs in the page */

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
const firstTile = async (page) => {
  await page.locator('main .ps-title-tile:visible').first().click(); // pages stay mounted when hidden
  await page.waitForTimeout(1200);
};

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
    hide.textContent = '.ps-nav-rail-item[data-key="status"], .ps-nav-rail-item[data-key="logs"] { display: none !important; }';
    document.addEventListener('DOMContentLoaded', () => document.head.append(hide));
  },
  ready: async (page) => {
    await page.locator('.ps-app-shell').waitFor({ timeout: 60_000 });
    await page.waitForTimeout(800);
  },
  screens: [
    { name: 'Player · empty' },
    { name: 'Music · albums', steps: nav('Music') },
    { name: 'Music · an album', steps: then(nav('Music'), firstTile) },
    { name: 'Music · songs', steps: then(nav('Music'), view('Music views', 'Songs')) },
    { name: 'Music · artists', steps: then(nav('Music'), view('Music views', 'Artists')) },
    { name: 'Streaming · home', steps: nav('Streaming'), wait: 1500 },
    { name: 'Streaming · movies', steps: then(nav('Streaming'), view('Streaming views', 'Movies')), wait: 1500 },
    { name: 'Streaming · series', steps: then(nav('Streaming'), view('Streaming views', 'Series')), wait: 1500 },
    { name: 'Streaming · clips', steps: then(nav('Streaming'), view('Streaming views', 'Clips')), wait: 1500 },
    { name: 'Streaming · a title', steps: then(nav('Streaming'), firstTile), wait: 1500 },
    { name: 'Library · overview', steps: nav('Library') },
    { name: 'Streaming · watchlists', steps: then(nav('Streaming'), view('Streaming views', 'Watchlists')) },
    { name: 'Streaming · collections', steps: then(nav('Streaming'), view('Streaming views', 'Collections')) },
    { name: 'Library · playlists', steps: then(nav('Library'), view('Library sections', 'Playlists')) },
    { name: 'Settings', steps: account('Settings') },
    { name: 'Appearance', steps: account('Appearance') },
    { name: 'Help', steps: async (p) => { await p.getByRole('button', { name: 'Help', exact: true }).click(); await p.waitForTimeout(700); } },
  ],
};
