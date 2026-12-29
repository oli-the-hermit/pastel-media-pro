/**
 * The web build served by a host (`npm run web:build`): the page is in a browser and everything it shows comes from
 * the host, behind a log-in. These four calls are the whole contract with it (`scripts/web-host/serve.ts` answers
 * them today): the session, log-in, log-out and the library. The desktop app and the dev server never make them.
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

/** The host's library, as JSON; nothing when there is no session, which also brings the log-in page back. */
export async function fetchHostLibrary(): Promise<unknown> {
  const res = await fetch('/api/library', { cache: 'no-store' });
  if (res.status === 401) {
    lost.forEach((run) => run());
    return undefined;
  }
  if (!res.ok) throw new Error(`library: ${res.status}`);
  return res.json();
}
