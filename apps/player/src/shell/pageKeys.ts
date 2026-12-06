/**
 * The keys of every page, listed in Help: Esc and Backspace go back one layer, "/" goes to the page's search field.
 * Never while typing, in a dialog or a menu (Esc closes those), and never when something else already used the key
 * (a selection that Esc leaves). The arrow keys are the design system's (`useSpatialFocus`, on each page in `App`).
 * A remote's Back key goes back one layer wherever the focus is: it closes a menu or a dialog too, as Esc does there.
 * On a page with nothing to go back to, Back is handed to `onRootBack`: in Big Picture that is the menu to leave it
 * or to close the app (a controller's B arrives here too, as Esc). Big Picture's bar has a button that does the
 * same (`pageBack`), for a remote with no such key.
 */
import { useEffect, useRef } from 'react';
import { isBlockingOverlayOpen, performIntent } from '@pastel-studio/react';
import { TYPING, type KeyLike } from './shortcuts';

export type PageKeyAction = 'back' | 'search';

/** Something open that keeps the keyboard to itself. */
const OWN_LAYER = '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"]';

/** What a key does on a page, or `null` when it is not one of the page's keys here. */
export function pageKeyFor(e: KeyLike): PageKeyAction | null {
  if (e.ctrlKey || e.altKey || e.metaKey) return null;
  const el = e.target instanceof Element ? e.target : null;
  if (el?.closest(TYPING) || el?.closest(OWN_LAYER)) return null;
  if (e.key === 'Escape' || e.key === 'Backspace') return 'back';
  return e.key === '/' ? 'search' : null;
}

/** The page that shows now: `App` marks it. */
const ACTIVE = '[data-mp-page="active"]';
const shown = (el: HTMLElement | null | undefined): el is HTMLElement => !!el && !el.closest('[hidden], [inert]');

/**
 * One step back on the page that shows; says whether something took it. It presses the page's Back button
 * (`data-back`), so it does exactly what the button does: the page under it shows, with the focus on the tile
 * that was opened. A page with nothing open over it has no such button: `onRootBack` may take it.
 */
export function pageBack(onRootBack?: () => boolean): boolean {
  const page = document.querySelector(ACTIVE);
  const back = page?.querySelector<HTMLElement>('[data-back]');
  if (shown(back)) {
    back.click();
    return true;
  }
  // A playing video goes back by itself (`VideoView`, whose listener comes after the key's): it is its.
  return !page?.querySelector('.mp-video') && !!onRootBack?.();
}

/**
 * Runs the pages' keys on the window. Back is `pageBack`: the Back button of the page that shows, else
 * `onRootBack`, else the key is left alone.
 */
export function usePageKeys(onRootBack?: () => boolean): void {
  const rootBack = useRef(onRootBack);
  rootBack.current = onRootBack;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // A remote's Back key is Esc for whatever has the focus: a menu, a dialog, a field, else the page (below).
      if (e.key === 'BrowserBack' && !e.defaultPrevented && !e.ctrlKey && !e.altKey && !e.metaKey) {
        e.preventDefault();
        performIntent('back');
        return;
      }
      if (e.defaultPrevented || isBlockingOverlayOpen()) return;
      const action = pageKeyFor(e);
      if (!action) return;
      if (action === 'back') {
        if (pageBack(rootBack.current)) e.preventDefault();
        return;
      }
      const field = document.querySelector(ACTIVE)?.querySelector<HTMLInputElement>('.mp-search input');
      if (!shown(field) || field.disabled) return;
      // The key is not typed into the field.
      e.preventDefault();
      field.focus();
      field.select();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
}
