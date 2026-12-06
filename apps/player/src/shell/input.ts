/**
 * A controller, or a TV remote that arrives as one (Plan 8, Round L). The design system reads the pad and says what
 * each button means (`createGamepadSource`), and does what the pages already know as keys (`performIntent`): the
 * arrows, Enter, Esc. What is the app's own is here: playing, seeking, the next and the previous one, the sections.
 *
 * A accept · B and View back · X the tile's Play, else play or pause · Y the tile's menu · Menu a row's "See all" ·
 * LB and RB the section before and after (in a video: the previous and the next one) · LT and RT back and forward
 * 10 seconds · the left stick as the D-pad · the right stick scrolls. Listed in Help.
 *
 * B is Esc, so in Big Picture, on a page with nothing to go back to, it opens the menu to leave Big Picture or to
 * close the app (`pageKeys.ts`).
 */
import { useEffect, useRef } from 'react';
import { createGamepadSource, isBlockingOverlayOpen, performIntent, scrollFocused, type GamepadSource, type InputIntent } from '@pastel-studio/react';

/** What the pad can do in the app beyond the keys of a page. */
export interface PadActions {
  /** Something plays: a song or a video. */
  playing: boolean;
  /** A video fills the player page. */
  watching: boolean;
  toggle: () => void;
  skip: (seconds: number) => void;
  next: () => void;
  previous: () => void;
  /** To the section before (-1) or after (1) in the menu at the side. */
  section: (step: 1 | -1) => void;
  /**
   * Asked before anything a controller does. `true` takes it: the first press in the normal window shows the offer
   * to open Big Picture and does nothing else (`BigPictureDialogs.tsx`).
   */
  woke?: () => boolean;
}

/** How far LT and RT go, in seconds; held, they go on. */
export const PAD_SEEK_S = 10;

/** The page that shows now: `App` marks it. */
const page = () => document.querySelector<HTMLElement>('[data-mp-page="active"]');
const options = { root: page };

/** Does what an intent means in this app, and says whether something took it. */
export function runIntent(intent: InputIntent, app: PadActions): boolean {
  const playing = (act: () => void) => {
    if (!app.playing) return false;
    act();
    return true;
  };
  switch (intent) {
    case 'accept':
      // With the focus nowhere (a page just opened), or on a video itself and not on one of its buttons, A is
      // play or pause.
      return performIntent(intent, options) || ((document.activeElement === document.body || app.watching) && playing(app.toggle));
    case 'play':
      return performIntent(intent, options) || playing(app.toggle);
    case 'playPause':
      return playing(app.toggle);
    case 'seekBack':
      return playing(() => app.skip(-PAD_SEEK_S));
    case 'seekForward':
      return playing(() => app.skip(PAD_SEEK_S));
    case 'next':
      return playing(app.next);
    case 'previous':
      return playing(app.previous);
    case 'sectionPrevious':
    case 'sectionNext': {
      const step = intent === 'sectionNext' ? 1 : -1;
      // While a video is watched the shoulders are its own: the episode before and after.
      if (app.watching) return playing(step === 1 ? app.next : app.previous);
      if (isBlockingOverlayOpen()) return false;
      app.section(step);
      return true;
    }
    default:
      return performIntent(intent, options);
  }
}

let source: GamepadSource | null = null;

/**
 * Stops the pad from doing anything until what it returns is called: for the input test in About, which shows
 * what a pad sends without acting on it.
 */
export function suspendPad(): () => void {
  return source?.suspend() ?? (() => {});
}

/** Listens to controllers for as long as the app runs. `actions` may change with every render. */
export function usePadInput(actions: PadActions): void {
  const latest = useRef(actions);
  latest.current = actions;
  useEffect(() => {
    const pad = createGamepadSource({
      onIntent: (intent) => void (latest.current.woke?.() || runIntent(intent, latest.current)),
      onScroll: (dx, dy) => void (latest.current.woke?.() || scrollFocused(dx, dy, options)),
    });
    source = pad;
    pad.start();
    return () => {
      pad.stop();
      if (source === pad) source = null;
    };
  }, []);
}
