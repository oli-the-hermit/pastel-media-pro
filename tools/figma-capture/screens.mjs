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

/* global localStorage -- prepare() runs in the page */

const nav = (label) => async (page) => {
  await page.getByRole('navigation', { name: 'Main' }).getByRole('button', { name: label, exact: true }).click();
  await page.waitForTimeout(900);
};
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
  /** Runs in the page before the app: the theme the app paints in, its own accent, Streaming shown. */
  prepare: ({ theme }) => {
    localStorage.setItem('pastelmedia_theme_cache', theme);
    localStorage.setItem('pastelmedia_accent_cache', 'solar-lime');
    localStorage.setItem('pastelmedia_settings', JSON.stringify({ showStreaming: true, startOn: 'player' }));
  },
  ready: async (page) => {
    await page.locator('.ps-app-shell').waitFor({ timeout: 60_000 });
    await page.waitForTimeout(800);
  },
  screens: [
    { name: 'Player · empty' },
    { name: 'Music · albums', steps: nav('Music') },
    { name: 'Music · an album', steps: async (p) => { await nav('Music')(p); await firstTile(p); } },
    { name: 'Streaming · home', steps: nav('Streaming'), wait: 1500 },
    { name: 'Streaming · a title', steps: async (p) => { await nav('Streaming')(p); await firstTile(p); }, wait: 1500 },
    { name: 'Library', steps: nav('Library') },
    { name: 'Settings', steps: account('Settings') },
    { name: 'Appearance', steps: account('Appearance') },
    { name: 'Help', steps: async (p) => { await p.getByRole('button', { name: 'Help', exact: true }).click(); await p.waitForTimeout(700); } },
  ],
};
