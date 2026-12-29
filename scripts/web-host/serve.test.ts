// @vitest-environment node
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { createHost, HOST } from './serve.ts';

const PASSWORD = 'correct horse';
const SERVE = fileURLToPath(new URL('serve.ts', import.meta.url));
const LIBRARY = fileURLToPath(new URL('sample-library.json', import.meta.url));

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
  server = createHost({ password: PASSWORD, root: path.join(folder, 'web'), library: LIBRARY, now: () => clock });
  await new Promise<void>((resolve) => server.listen(0, HOST, resolve));
  port = (server.address() as AddressInfo).port;
  return () => new Promise<void>((resolve) => void server.close(() => resolve()));
});

/** A request with its path as written: `fetch` would resolve ".." before sending it. */
function ask(method: string, target: string, { body, headers }: { body?: string; headers?: Record<string, string> } = {}) {
  return new Promise<{ status: number; text: string; cookie: string }>((resolve, reject) => {
    const req = http.request({ host: HOST, port, method, path: target, headers, agent: false }, (res) => {
      let text = '';
      res.on('data', (chunk) => (text += chunk));
      res.on('end', () => resolve({ status: res.statusCode!, text, cookie: res.headers['set-cookie']?.[0] ?? '' }));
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

  it('does not start without a password', () => {
    const env = { ...process.env };
    delete env.PASTEL_HOST_PASSWORD;
    const run = spawnSync(process.execPath, [SERVE], { env, encoding: 'utf8', timeout: 20_000 });
    expect(run.status).toBe(1);
    expect(run.stderr).toContain('PASTEL_HOST_PASSWORD');
  });
});
