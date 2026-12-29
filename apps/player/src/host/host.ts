/**
 * The web build served by a host (`npm run web:build`): the page is in a browser and everything it shows comes from
 * the host, behind a log-in. These calls are the whole contract with it (`scripts/web-host/serve.ts` stands in for
 * the host): the session, log-in, log-out, the library, an album's cover and the pictures. The desktop app and the
 * dev server never make them.
 */

/** Set by the web build (vite.config.ts, mode `web`). */
export const isWebHost = () => !!import.meta.env.VITE_WEB_HOST;

export type LoginResult = 'ok' | 'wrong' | 'wait' | 'unreachable';

const lost = new Set<() => void>();

/** `run` when the host no longer knows this browser (it was restarted, or another tab signed out). */
export function onSessionLost(run: () => void): () => void {
  lost.add(run);
  return () => lost.delete(run);
}

const sessionLost = () => lost.forEach((run) => run());

/** A picture's address on the host. The names are the ones the desktop window asks its own address for. */
export const artAddress = (name: string) => `/api/art/${name}`;

/** Whether this browser is signed in. Throws when the host can't be asked. */
export async function readSession(): Promise<boolean> {
  const res = await fetch('/api/session', { cache: 'no-store' });
  if (res.status === 401) return false;
  if (!res.ok) throw new Error(`session: ${res.status}`);
  return true;
}

export async function logIn(password: string): Promise<LoginResult> {
  try {
    const res = await fetch('/api/login', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ password }) });
    if (res.ok) return 'ok';
    if (res.status === 401) return 'wrong';
    if (res.status === 429) return 'wait';
    return 'unreachable';
  } catch {
    return 'unreachable';
  }
}

/** False when the host could not be told: the session is then still open. */
export async function logOut(): Promise<boolean> {
  try {
    return (await fetch('/api/logout', { method: 'POST' })).ok;
  } catch {
    return false;
  }
}

/**
 * The name of the picture that is an album's cover, or null for an album without one. Throws when it can't be told,
 * which also brings the log-in page back when there is no session.
 */
export async function fetchHostCover(albumId: string): Promise<string | null> {
  const res = await fetch(`/api/cover/${encodeURIComponent(albumId)}`, { cache: 'no-store' });
  if (res.status === 401) sessionLost();
  if (!res.ok) throw new Error(`cover: ${res.status}`);
  return ((await res.json()) as { picture: string | null }).picture;
}

/** After the host said it still knows this browser, failed pictures are not asked about for this long. */
const QUIET_MS = 30_000;

/**
 * An `<img>` can't say what its address answered: when one of the host's pictures fails to load, the host is asked
 * whether it still knows this browser. A library can lack many pictures, so one answer of yes stands for a while.
 * Returns how to stop watching.
 */
export function watchPictures(): () => void {
  let asking = false;
  let quietUntil = 0;
  const failed = (event: Event) => {
    const picture = event.target;
    if (asking || Date.now() < quietUntil || !(picture instanceof HTMLImageElement) || !picture.getAttribute('src')?.startsWith(artAddress(''))) return;
    asking = true;
    void readSession()
      .then(
        (signedIn) => {
          if (signedIn) quietUntil = Date.now() + QUIET_MS;
          else sessionLost();
        },
        () => {},
      )
      .finally(() => {
        asking = false;
      });
  };
  // A picture's error doesn't bubble: it is caught on its way down.
  window.addEventListener('error', failed, true);
  return () => window.removeEventListener('error', failed, true);
}

/** The host's library, as JSON; nothing when there is no session, which also brings the log-in page back. */
export async function fetchHostLibrary(): Promise<unknown> {
  const res = await fetch('/api/library', { cache: 'no-store' });
  if (res.status === 401) {
    sessionLost();
    return undefined;
  }
  if (!res.ok) throw new Error(`library: ${res.status}`);
  return res.json();
}
