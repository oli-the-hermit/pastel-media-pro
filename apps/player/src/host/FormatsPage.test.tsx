import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '../App';
import { strings } from '../strings';
import { FORMATS } from './formats';

const words = strings.formats;
let signedIn = true;

beforeEach(() => {
  signedIn = true;
  window.location.hash = '#formats';
  vi.stubEnv('VITE_WEB_HOST', '1');
  vi.stubGlobal('fetch', async () => new Response(null, { status: signedIn ? 200 : 401 }));
  // A browser that plays H.264 and MP3, streams H.264 only, and decodes H.264 by its hardware.
  vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockImplementation((type) => (type.includes('avc1') ? 'probably' : type === 'audio/mpeg' ? 'maybe' : ''));
  vi.stubGlobal('MediaSource', { isTypeSupported: (type: string) => type.startsWith('video/mp4') && type.includes('avc1') });
});
afterEach(() => {
  window.location.hash = '';
  vi.restoreAllMocks();
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
  Reflect.deleteProperty(navigator, 'mediaCapabilities');
});

function decodes() {
  Object.defineProperty(navigator, 'mediaCapabilities', {
    configurable: true,
    value: {
      decodingInfo: async (asked: { video?: { contentType: string }; audio?: { contentType: string } }) => {
        const type = (asked.video ?? asked.audio)!.contentType;
        if (type.includes('dtsc')) throw new TypeError('not a type');
        return { supported: type.includes('avc1'), smooth: true, powerEfficient: type.startsWith('video/mp4') };
      },
    },
  });
}

const row = (name: string) => screen.getByRole('rowheader', { name }).closest('tr')!;
const cells = (name: string) => within(row(name)).getAllByRole('cell').map((c) => c.textContent);
const copy = () => screen.getByRole('button', { name: words.copy });
const ready = () => waitFor(() => expect(copy().hasAttribute('disabled')).toBe(false));

describe('the format test page', () => {
  it('shows the browser’s three answers for every format', async () => {
    decodes();
    render(<App />);
    await screen.findByRole('table');
    await ready();
    expect(screen.getAllByRole('rowheader')).toHaveLength(FORMATS.length);
    expect(cells(words.names.mp4H264)).toEqual(['probably', 'yes', 'yes, smooth, efficient']);
    expect(cells(words.names.mkvH264)).toEqual(['probably', 'no', 'yes, smooth']);
    expect(cells(words.names.mp3)).toEqual(['maybe', 'no', 'no']);
    expect(cells(words.names.dts)).toEqual(['no', 'no', 'no']);
    expect(screen.queryByRole('navigation', { name: strings.nav.label })).toBeNull();
  });

  it('says where the browser has no way of being asked', async () => {
    vi.stubGlobal('MediaSource', undefined);
    render(<App />);
    await screen.findByRole('table');
    await ready();
    expect(cells(words.names.aac)).toEqual(['no', words.answers.unavailable, words.answers.unavailable]);
  });

  it('copies the table as text, with the browser’s name', async () => {
    decodes();
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole('table');
    await ready();
    await user.click(copy());
    expect(await screen.findByText(words.copied)).toBeTruthy();
    const text = await navigator.clipboard.readText();
    expect(text).toContain(`${words.browser}: ${navigator.userAgent}`);
    expect(text).toContain(`${words.names.mp4H264} (video/mp4; codecs="avc1.640028") | probably | yes | yes, smooth, efficient`);
    expect(text.split('\n')).toHaveLength(FORMATS.length + 3);
  });

  it('shows the text to select where it can’t be copied', async () => {
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole('table');
    await ready();
    vi.spyOn(navigator.clipboard, 'writeText').mockRejectedValue(new Error('refused'));
    await user.click(copy());
    expect(await screen.findByText(words.copyFailed)).toBeTruthy();
    expect((screen.getByRole('textbox', { name: words.copy }) as HTMLTextAreaElement).value).toContain(words.names.flac);
  });

  it('is behind the log-in', async () => {
    signedIn = false;
    render(<App />);
    expect(await screen.findByLabelText(strings.signIn.password, { selector: 'input' })).toBeTruthy();
    expect(screen.queryByRole('table')).toBeNull();
  });

  it('gives way to the app when the address changes', async () => {
    render(<App />);
    await screen.findByRole('table');
    window.location.hash = '';
    expect(await screen.findByRole('navigation', { name: strings.nav.label })).toBeTruthy();
  });
});
