// @vitest-environment node
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import type { Library } from '../../apps/player/src/media/library.ts';
import { createHost, HOST } from './serve.ts';

const PASSWORD = 'correct horse';
const SERVE = fileURLToPath(new URL('serve.ts', import.meta.url));
const LIBRARY = fileURLToPath(new URL('sample-library.json', import.meta.url));
const PICTURES = fileURLToPath(new URL('pictures', import.meta.url));

let folder = '';
let server: http.Server;
let port = 0;
let clock = 0;

beforeAll(() => {
  folder = fs.mkdtempSync(path.join(os.tmpdir(), 'pmp-host-'));
  fs.mkdirSync(path.join(folder, 'web', 'assets'), { recursive: true });
  fs.writeFileSync(path.join(folder, 'web', 'index.html'), '<!doctype html>the page');
  fs.writeFileSync(path.join(folder, 'web', 'assets', 'app.js'), 'js');
  fs.writeFileSync(path.join(folder, 'secret.txt'), 'not for the browser');
});
afterAll(() => fs.rmSync(folder, { recursive: true, force: true }));

beforeEach(async () => {
  clock = 0;
  server = createHost({ password: PASSWORD, root: path.join(folder, 'web'), library: LIBRARY, pictures: PICTURES, names: ['pc.example.ts.net'], now: () => clock });
  await new Promise<void>((resolve) => server.listen(0, HOST, resolve));
  port = (server.address() as AddressInfo).port;
  return () => new Promise<void>((resolve) => void server.close(() => resolve()));
});

/** A request with its path as written: `fetch` would resolve ".." before sending it. */
function ask(method: string, target: string, { body, headers }: { body?: string; headers?: Record<string, string> } = {}) {
  return new Promise<{ status: number; text: string; cookie: string; head: http.IncomingHttpHeaders }>((resolve, reject) => {
    const req = http.request({ host: HOST, port, method, path: target, headers, agent: false }, (res) => {
      let text = '';
      res.on('data', (chunk) => (text += chunk));
      res.on('end', () => resolve({ status: res.statusCode!, text, cookie: res.headers['set-cookie']?.[0] ?? '', head: res.headers }));
    });
    req.on('error', reject);
    req.end(body);
  });
}

const JSON_TYPE = { 'Content-Type': 'application/json' };
const logIn = (password: string, headers?: Record<string, string>) => ask('POST', '/api/login', { body: JSON.stringify({ password }), headers: { ...JSON_TYPE, ...headers } });
const signedIn = async () => ({ Cookie: (await logIn(PASSWORD)).cookie.split(';')[0]! });

describe('the stand-in host', () => {
  it('answers 401 to everything under /api/ while signed out, and serves the page', async () => {
    expect((await ask('GET', '/api/session')).status).toBe(401);
    expect((await ask('GET', '/api/library')).status).toBe(401);
    expect((await ask('GET', '/api/anything')).status).toBe(401);
    expect((await ask('GET', '/api/library', { headers: { Cookie: 'pmp_session=made-up' } })).status).toBe(401);
    expect(await ask('GET', '/')).toMatchObject({ status: 200, text: '<!doctype html>the page' });
    expect((await ask('GET', '/assets/app.js')).status).toBe(200);
  });

  it('refuses a wrong password, and anything that is not one', async () => {
    expect(await logIn('wrong')).toMatchObject({ status: 401, cookie: '' });
    for (const body of ['not json', 'null', 'x'.repeat(100_000)]) {
      expect((await ask('POST', '/api/login', { body, headers: JSON_TYPE })).status).toBe(401);
    }
  });

  it('gives a session for the right password, which opens the library', async () => {
    const res = await logIn(PASSWORD);
    expect(res.status).toBe(204);
    expect(res.cookie).toMatch(/^pmp_session=[\w-]{43}; HttpOnly; SameSite=Strict; Path=\/$/);
    const headers = { Cookie: `other=1; ${res.cookie.split(';')[0]}` };
    expect(await ask('GET', '/api/session', { headers })).toMatchObject({ status: 200, text: '{"user":"owner"}' });
    const library = await ask('GET', '/api/library', { headers });
    expect(library.status).toBe(200);
    expect(JSON.parse(library.text)).toEqual(JSON.parse(fs.readFileSync(LIBRARY, 'utf8')));
    expect((await ask('GET', '/api/anything', { headers })).status).toBe(404);
    expect((await logIn(PASSWORD, headers)).status).toBe(204);
  });

  it('marks the cookie Secure when the request came through HTTPS', async () => {
    expect((await logIn(PASSWORD, { 'X-Forwarded-Proto': 'https' })).cookie).toContain('; Secure');
  });

  it('makes a browser wait a minute after 5 wrong passwords', async () => {
    for (let i = 0; i < 5; i++) expect((await logIn('wrong')).status).toBe(401);
    expect((await logIn('wrong')).status).toBe(429);
    expect((await logIn(PASSWORD)).status).toBe(429);
    clock += 59_000;
    expect((await logIn(PASSWORD)).status).toBe(429);
    clock += 1_000;
    expect((await logIn(PASSWORD)).status).toBe(204);
  });

  it('counts wrong passwords that arrive all at once', async () => {
    const statuses = (await Promise.all(Array.from({ length: 12 }, () => logIn('wrong')))).map((r) => r.status);
    expect(statuses.filter((s) => s === 401)).toHaveLength(5);
    expect(statuses.filter((s) => s === 429)).toHaveLength(7);
  });

  it('answers 403 to a POST from another site’s page, which uses up no tries', async () => {
    for (let i = 0; i < 6; i++) expect((await logIn('wrong', { Origin: 'https://evil.example' })).status).toBe(403);
    expect((await logIn(PASSWORD, { Origin: 'null' })).status).toBe(403);
    expect((await logIn(PASSWORD, { Origin: `http://${HOST}:1` })).status).toBe(403);
    const headers = await signedIn();
    expect((await ask('POST', '/api/logout', { headers: { ...headers, Origin: 'https://evil.example' } })).status).toBe(403);
    expect((await ask('GET', '/api/session', { headers })).status).toBe(200);
    expect((await logIn(PASSWORD, { Origin: `http://${HOST}:${port}` })).status).toBe(204);
  });

  it('answers 415 to a log-in that is not sent as JSON, which uses up no tries', async () => {
    const body = JSON.stringify({ password: PASSWORD });
    for (const type of ['text/plain', 'application/x-www-form-urlencoded', 'text/plain;application/json', '']) {
      for (let i = 0; i < 2; i++) expect((await ask('POST', '/api/login', { body, headers: { 'Content-Type': type } })).status, type).toBe(415);
    }
    expect((await ask('POST', '/api/login', { body })).status).toBe(415);
    expect((await ask('POST', '/api/login', { body, headers: { 'Content-Type': 'Application/JSON; charset=utf-8' } })).status).toBe(204);
  });

  it('ends the session at sign-out', async () => {
    const headers = await signedIn();
    const out = await ask('POST', '/api/logout', { headers });
    expect(out.status).toBe(204);
    expect(out.cookie).toContain('Max-Age=0');
    expect((await ask('GET', '/api/library', { headers })).status).toBe(401);
    expect((await ask('POST', '/api/logout')).status).toBe(204);
  });

  it('serves nothing from outside the web build', async () => {
    for (const target of ['/../secret.txt', '/%2e%2e/secret.txt', '/..%2fsecret.txt', '/assets/../../secret.txt', '/%zz', '/%00', '/assets', '/nothing']) {
      const res = await ask('GET', target);
      expect(res.status, target).toBe(404);
      expect(res.text, target).not.toContain('not for the browser');
    }
  });

  it('names an album’s cover, and gives each picture by its name in its three sizes', async () => {
    const headers = await signedIn();
    const sample = JSON.parse(fs.readFileSync(LIBRARY, 'utf8')) as Library;
    for (const album of sample.albums) {
      const res = await ask('GET', `/api/cover/${album.id}`, { headers });
      expect(res.status).toBe(200);
      expect((JSON.parse(res.text) as { picture: string }).picture).toMatch(/^[0-9a-f]{32}$/);
    }
    expect((await ask('GET', '/api/cover/nothing', { headers })).text).toBe('{"picture":null}');
    expect((await ask('GET', '/api/cover/constructor', { headers })).text).toBe('{"picture":null}');
    const videos = [...sample.movies, ...sample.series.flatMap((s) => [s, ...s.episodes])];
    const named = videos.flatMap((v) => [v.poster, v.backdrop, 'still' in v ? v.still : null]).filter((n): n is string => !!n);
    for (const name of new Set(named.flatMap((n) => [n, `${n}-s`, `${n}-m`]))) {
      const res = await ask('GET', `/api/art/${name}`, { headers });
      expect(res.status, name).toBe(200);
      expect(res.head['content-type']).toBe('image/png');
      expect(res.head['cache-control']).toBe('private, max-age=31536000, immutable');
    }
    expect((await ask('GET', '/api/art/ping', { headers })).status).toBe(200);
  });

  it('gives no picture without a session, nor anything that is not a picture’s name', async () => {
    const [name] = fs.readdirSync(PICTURES).filter((f) => f.endsWith('.png'));
    expect((await ask('GET', `/api/art/${name!.replace('.png', '')}`)).status).toBe(401);
    expect((await ask('GET', '/api/cover/a1')).status).toBe(401);
    expect((await ask('GET', '/api/media/v/m1')).status).toBe(401);
    const headers = await signedIn();
    for (const target of [`/api/art/${name}`, '/api/art/covers.json', '/api/art/..%2fserve.ts', '/api/art/../serve.ts', '/api/art/scrub/x/0', `/api/art/${'0'.repeat(32)}`, '/api/media/v/m1', '/api/media/t/t1']) {
      expect((await ask('GET', target, { headers })).status, target).toBe(404);
    }
    expect((await ask('GET', '/api/library', { headers })).head['cache-control']).toBe('no-store');
  });

  it('answers only to its own names', async () => {
    for (const host of ['evil.example', `evil.example:${port}`, '127.0.0.1:1']) {
      expect((await ask('GET', '/', { headers: { Host: host } })).status, host).toBe(421);
      expect((await logIn(PASSWORD, { Host: host })).status, host).toBe(421);
    }
    expect((await ask('GET', '/', { headers: { Host: `localhost:${port}` } })).status).toBe(200);
    expect((await ask('GET', '/', { headers: { Host: 'PC.example.ts.net' } })).status).toBe(200);
  });

  it('tells the browser not to frame or guess, and the page to load only the host’s own', async () => {
    const page = await ask('GET', '/');
    expect(page.head).toMatchObject({ 'x-content-type-options': 'nosniff', 'referrer-policy': 'no-referrer', 'x-frame-options': 'DENY' });
    expect(page.head['content-security-policy']).toContain("img-src 'self' data: blob:");
    expect(page.head['content-security-policy']).toContain("connect-src 'self';");
    expect((await ask('GET', '/api/session')).head['x-frame-options']).toBe('DENY');
  });

  it('sends a library without a path or a folder of the computer', () => {
    const sample = JSON.parse(fs.readFileSync(LIBRARY, 'utf8')) as Library;
    expect(sample.roots).toEqual(['1']);
    for (const t of sample.tracks) expect(t.path).toBe(`/api/media/t/${t.id}`);
    for (const v of [...sample.movies, ...sample.series.flatMap((s) => s.episodes)]) expect(v.path).toBe(`/api/media/v/${v.id}`);
  });

  it('does not start without a password', () => {
    const env = { ...process.env };
    delete env.PASTEL_HOST_PASSWORD;
    const run = spawnSync(process.execPath, [SERVE], { env, encoding: 'utf8', timeout: 20_000 });
    expect(run.status).toBe(1);
    expect(run.stderr).toContain('PASTEL_HOST_PASSWORD');
  });
});
