/**
 * A STAND-IN HOST for the web build: the Rust host mode is the real one. It serves the built page behind a log-in, a
 * sample library of invented titles and its invented pictures. It reads no real library and plays nothing.
 *
 *   PASTEL_HOST_PASSWORD=… npm run web:host       (after `npm run web:build`; PASTEL_HOST_PORT, 3320 by default;
 *                                                 PASTEL_HOST_NAMES for other names it is reached by)
 *
 * It listens on this machine only (127.0.0.1), with no option to listen wider. The page's files are public; everything
 * under /api/ needs the session. The calls are the contract with the page (apps/player/src/host/host.ts). Unlike the
 * real host it counts wrong passwords for everyone together, and its sessions don't expire.
 */
import { randomBytes, scryptSync, timingSafeEqual } from 'node:crypto';
import fs from 'node:fs';
import http, { type IncomingMessage, type ServerResponse } from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const HOST = '127.0.0.1';
const COOKIE = 'pmp_session';
const TRIES = 5;
const WAIT_MS = 60_000;

/** On every answer. */
const SAFETY = { 'X-Content-Type-Options': 'nosniff', 'Referrer-Policy': 'no-referrer', 'X-Frame-Options': 'DENY' };
/** On the page, like the desktop window's (tauri.conf.json): it loads and asks nothing that is not this host's. */
const POLICY =
  "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; " +
  "worker-src 'self' blob:; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
/** A picture's name is what it holds, so a browser may keep it. */
const KEEP = 'private, max-age=31536000, immutable';
/** A picture of one point. */
const PING = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==', 'base64');

const TYPES: Record<string, string> = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8',
  '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png', '.jpg': 'image/jpeg',
  '.ico': 'image/x-icon', '.woff': 'font/woff', '.woff2': 'font/woff2',
};

export interface HostOptions {
  password: string;
  /** The web build's folder: the only one files are served from. */
  root: string;
  /** The library's JSON file. */
  library: string;
  /** The folder of its pictures (`<hash>.png`), and `covers.json`: which is each album's cover. */
  pictures: string;
  /** The names this host answers to besides 127.0.0.1 and localhost, with their port where it is not the usual one. */
  names?: string[];
  now?: () => number;
}

export function createHost({ password, root, library, pictures, names = [], now = Date.now }: HostOptions): http.Server {
  if (!password) throw new Error('A password is needed.');
  const salt = randomBytes(16);
  const hash = scryptSync(password, salt, 64);
  const sessions = new Set<string>();
  let wrong = 0;
  let lockedUntil = 0;

  const sessionOf = (req: IncomingMessage) => {
    const token = new RegExp(`(?:^|;\\s*)${COOKIE}=([^;]*)`).exec(req.headers.cookie ?? '')?.[1];
    return token && sessions.has(token) ? token : undefined;
  };

  const cookie = (req: IncomingMessage, value: string, more = '') =>
    `${COOKIE}=${value}; HttpOnly; SameSite=Strict; Path=/${req.headers['x-forwarded-proto'] === 'https' ? '; Secure' : ''}${more}`;

  const answer = (res: ServerResponse, status: number, body?: string | Buffer, type = 'application/json', more: Record<string, string> = {}) => {
    res.writeHead(status, { 'Cache-Control': 'no-store', ...SAFETY, ...(body === undefined ? {} : { 'Content-Type': type }), ...more });
    res.end(body);
  };

  /** A name it doesn't know is another site's, pointed at this machine. */
  const knownName = (req: IncomingMessage) => {
    const port = req.socket.localPort;
    return [`127.0.0.1:${port}`, `localhost:${port}`, ...names].includes(req.headers.host?.toLowerCase() ?? '');
  };

  function cover(res: ServerResponse, album: string) {
    const covers = JSON.parse(fs.readFileSync(path.join(pictures, 'covers.json'), 'utf8')) as Record<string, string>;
    answer(res, 200, JSON.stringify({ picture: Object.hasOwn(covers, album) ? covers[album] : null }));
  }

  /** A picture by its name, "<hash>", "<hash>-s" or "<hash>-m": the stand-in has one size of each. */
  function art(res: ServerResponse, name: string) {
    const hash = /^([0-9a-f]{32})(-[sm])?$/.exec(name)?.[1];
    const file = hash && path.join(pictures, `${hash}.png`);
    const found = name === 'ping' ? PING : file && fs.existsSync(file) ? fs.readFileSync(file) : undefined;
    if (!found) return answer(res, 404);
    answer(res, 200, found, 'image/png', { 'Cache-Control': KEEP });
  }

  /** Whether a browser says the request comes from another site's page. Requests without an Origin are not from one. */
  const fromElsewhere = ({ headers }: IncomingMessage) => {
    if (headers.origin === undefined) return false;
    try {
      return new URL(headers.origin).host !== headers.host?.toLowerCase();
    } catch {
      return true;
    }
  };

  /** The password a log-in sent; empty for anything that is not one. */
  async function sentPassword(req: IncomingMessage): Promise<string> {
    let body = '';
    for await (const chunk of req) if (body.length <= 4096) body += String(chunk);
    try {
      const sent = (JSON.parse(body) as { password?: unknown } | null)?.password;
      return typeof sent === 'string' ? sent : '';
    } catch {
      return '';
    }
  }

  async function logIn(req: IncomingMessage, res: ServerResponse) {
    const sent = await sentPassword(req);
    // Nothing below waits, so log-ins sent all at once are still counted one by one.
    if (now() < lockedUntil) return answer(res, 429);
    if (!timingSafeEqual(scryptSync(sent, salt, 64), hash)) {
      wrong += 1;
      if (wrong >= TRIES) {
        wrong = 0;
        lockedUntil = now() + WAIT_MS;
      }
      return answer(res, 401);
    }
    wrong = 0;
    const token = randomBytes(32).toString('base64url');
    sessions.add(token);
    res.setHeader('Set-Cookie', cookie(req, token));
    answer(res, 204);
  }

  async function api(req: IncomingMessage, res: ServerResponse, route: string) {
    // Another site's page must not try passwords, nor use up the tries. A form can't send JSON without being asked first.
    if (req.method === 'POST' && fromElsewhere(req)) return answer(res, 403);
    const session = sessionOf(req);
    if (route === 'POST /api/login') {
      if (req.headers['content-type']?.split(';')[0]!.trim().toLowerCase() !== 'application/json') return answer(res, 415);
      return session ? answer(res, 204) : logIn(req, res);
    }
    if (route === 'POST /api/logout') {
      if (session) sessions.delete(session);
      res.setHeader('Set-Cookie', cookie(req, '', '; Max-Age=0'));
      return answer(res, 204);
    }
    if (!session) return answer(res, 401);
    if (route === 'GET /api/session') return answer(res, 200, JSON.stringify({ user: 'owner' }));
    if (route === 'GET /api/library') return answer(res, 200, fs.readFileSync(library));
    const [, asked, name] = /^GET \/api\/(cover|art)\/([^/]+)$/.exec(route) ?? [];
    if (asked === 'cover') return cover(res, name!);
    if (asked === 'art') return art(res, name!);
    // Playing is step 3's: /api/media/ is not there yet, like any other address.
    answer(res, 404);
  }

  function file(req: IncomingMessage, res: ServerResponse, pathname: string) {
    if (req.method !== 'GET' && req.method !== 'HEAD') return answer(res, 404);
    const base = path.resolve(root);
    const wanted = path.resolve(base, `.${decodeURIComponent(pathname === '/' ? '/index.html' : pathname)}`);
    if (!wanted.startsWith(base + path.sep) || !fs.statSync(wanted).isFile()) return answer(res, 404);
    const type = TYPES[path.extname(wanted)] ?? 'application/octet-stream';
    answer(res, 200, fs.readFileSync(wanted), type, type.startsWith('text/html') ? { 'Content-Security-Policy': POLICY } : {});
  }

  return http.createServer((req, res) => {
    // The path as it was sent: a URL parser would quietly resolve its "..".
    const pathname = (req.url ?? '/').split('?')[0]!;
    const failed = () => (res.headersSent ? res.end() : answer(res, pathname.startsWith('/api/') ? 500 : 404));
    if (!knownName(req)) return void answer(res, 421);
    if (pathname.startsWith('/api/')) return void api(req, res, `${req.method} ${pathname}`).catch(failed);
    try {
      file(req, res, pathname);
    } catch {
      // No such file, or an address that can't be read.
      failed();
    }
  });
}

function main() {
  const root = fileURLToPath(new URL('../../apps/player/dist-web', import.meta.url));
  const password = process.env.PASTEL_HOST_PASSWORD;
  const port = Number(process.env.PASTEL_HOST_PORT ?? 3320);
  const refuse = (why: string) => {
    console.error(why);
    process.exit(1);
  };
  if (!password) refuse('The host did not start: set PASTEL_HOST_PASSWORD to the password the log-in page should ask for.');
  if (!fs.existsSync(path.join(root, 'index.html'))) refuse('The host did not start: there is no web build yet. Run npm run web:build first.');
  const library = fileURLToPath(new URL('sample-library.json', import.meta.url));
  const pictures = fileURLToPath(new URL('pictures', import.meta.url));
  const names = (process.env.PASTEL_HOST_NAMES ?? '').split(',').map((n) => n.trim().toLowerCase()).filter(Boolean);
  createHost({ password: password!, root, library, pictures, names }).listen(port, HOST, () => console.log(`Stand-in host on http://${HOST}:${port}`));
}

// Run by itself, not imported by its test (through a linked folder too, hence the real path).
if (process.argv[1] && fs.realpathSync(process.argv[1]) === fs.realpathSync(fileURLToPath(import.meta.url))) main();
