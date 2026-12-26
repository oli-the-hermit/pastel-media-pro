import { act, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import sample from '../../../../scripts/web-host/sample-library.json';
import { App } from '../App';
import type { Library } from '../media/library';
import { reloadSettings } from '../settings';
import { strings } from '../strings';

// The sample must be a library as the app reads one: the type check says so.
const library: Library = sample;

/** The host's side of the contract, in memory. */
const host = { signedIn: false, loginStatus: 0, down: false, calls: [] as string[] };

async function answer(url: string, init?: RequestInit): Promise<Response> {
  host.calls.push(`${init?.method ?? 'GET'} ${url}`);
  if (host.down) throw new TypeError('Failed to fetch');
  const empty = (status: number) => new Response(null, { status });
  if (url === '/api/login') {
    const { password } = JSON.parse(String(init?.body)) as { password: string };
    if (host.loginStatus) return empty(host.loginStatus);
    if (password !== 'right') return empty(401);
    host.signedIn = true;
    return empty(204);
  }
  if (url === '/api/logout') {
    host.signedIn = false;
    return empty(204);
  }
  if (!host.signedIn) return empty(401);
  if (url === '/api/session') return Response.json({ user: 'owner' });
  if (url === '/api/library') return Response.json(library);
  return empty(404);
}

beforeEach(() => {
  reloadSettings();
  Object.assign(host, { signedIn: false, loginStatus: 0, down: false, calls: [] });
  vi.stubEnv('VITE_WEB_HOST', '1');
  vi.stubGlobal('fetch', answer);
});
afterEach(() => {
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

const nav = () => screen.queryByRole('navigation', { name: strings.nav.label });
const field = () => screen.findByLabelText(strings.signIn.password, { selector: 'input' });

async function signIn(user: ReturnType<typeof userEvent.setup>, password = 'right') {
  await user.clear(await field());
  await user.type(await field(), `${password}{Enter}`);
}

async function openPage(user: ReturnType<typeof userEvent.setup>, name: string) {
  await user.click(within(nav()!).getByRole('button', { name }));
}

describe('the web build behind a log-in', () => {
  it('shows the log-in page while signed out, and asks the host for nothing else', async () => {
    render(<App />);
    expect(await field()).toBeTruthy();
    expect(nav()).toBeNull();
    expect(host.calls).toEqual(['GET /api/session']);
  });

  it('says when the password is wrong, and when there were too many tries', async () => {
    const user = userEvent.setup();
    render(<App />);
    await signIn(user, 'wrong');
    expect((await screen.findByRole('alert')).textContent).toBe(strings.signIn.wrong);
    host.loginStatus = 429;
    await signIn(user);
    expect((await screen.findByRole('alert')).textContent).toBe(strings.signIn.wait);
    expect(nav()).toBeNull();
  });

  it('shows the library’s titles after the log-in', async () => {
    const user = userEvent.setup();
    render(<App />);
    await signIn(user);
    await screen.findByRole('navigation', { name: strings.nav.label });
    await openPage(user, strings.pages.music.label);
    expect((await screen.findAllByText(library.albums[0]!.title)).length).toBeGreaterThan(0);
    await openPage(user, strings.pages.streaming.label);
    expect((await screen.findAllByText(library.movies[0]!.title)).length).toBeGreaterThan(0);
    expect(screen.getAllByText(library.series[0]!.title).length).toBeGreaterThan(0);
  });

  it('goes back to the log-in page at sign-out', async () => {
    const user = userEvent.setup();
    host.signedIn = true;
    render(<App />);
    await screen.findByRole('navigation', { name: strings.nav.label });
    await user.click(screen.getByRole('button', { name: strings.account.defaultName }));
    await user.click(screen.getByRole('menuitem', { name: strings.signIn.signOut }));
    expect(await field()).toBeTruthy();
    expect(nav()).toBeNull();
    expect(host.calls).toContain('POST /api/logout');
  });

  it('goes back to the log-in page when the host no longer knows the browser', async () => {
    const user = userEvent.setup();
    host.signedIn = true;
    render(<App />);
    await screen.findByRole('navigation', { name: strings.nav.label });
    host.signedIn = false;
    await openPage(user, strings.pages.music.label);
    expect(await field()).toBeTruthy();
  });

  it('says when the host can’t be reached, and tries again', async () => {
    const user = userEvent.setup();
    host.down = true;
    render(<App />);
    expect((await screen.findByRole('alert')).textContent).toBe(strings.signIn.unreachable);
    host.down = false;
    await act(() => user.click(screen.getByRole('button', { name: strings.tryAgain })));
    expect(await field()).toBeTruthy();
  });
});
