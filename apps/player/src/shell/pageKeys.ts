/**
 * The keys of every page, listed in Help: Esc and Backspace go back one layer, "/" goes to the page's search field.
 * Never while typing, in a dialog or a menu (Esc closes those), and never when something else already used the key
 * (a selection that Esc leaves). The arrow keys are the design system's (`useSpatialFocus`, on each page in `App`).
 * Alt with ← or → goes back and forth as in a browser (ux.md §6, 2026-12-10), from a field too, since it types
 * nothing; a keyboard's Forward key and a mouse's back and forward buttons do the same. Forward presses the page's
 * Forward button (`data-forward`), which is there while a page that Back left can be returned to.
 * A remote's Back key goes back one layer wherever the focus is: it closes a menu or a dialog too, as Esc does there.
 * On a page with nothing to go back to, Back is handed to `onRootBack`: in Big Picture that is the menu to leave it
 * or to close the app (a controller's B arrives here too, as Esc). Big Picture's bar has a button that does the
 * same (`pageBack`), for a remote with no such key.
 */
import { useEffect, useRef } from 'react';
import { isBlockingOverlayOpen, performIntent } from '@pastel-studio/react';
import { TYPING, type KeyLike } from './shortcuts';

export type PageKeyAction = 'back' | 'forward' | 'search';

/** Something open that keeps the keyboard to itself. */
const OWN_LAYER = '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"]';

/** What a key does on a page, or `null` when it is not one of the page's keys here. */
export function pageKeyFor(e: KeyLike): PageKeyAction | null {
  const el = e.target instanceof Element ? e.target : null;
  if (e.altKey && !e.ctrlKey && !e.metaKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
    return el?.closest(OWN_LAYER) ? null : e.key === 'ArrowLeft' ? 'back' : 'forward';
  }
  if (e.ctrlKey || e.altKey || e.metaKey) return null;
  if (el?.closest(TYPING) || el?.closest(OWN_LAYER)) return null;
  if (e.key === 'Escape' || e.key === 'Backspace') return 'back';
  return e.key === '/' ? 'search' : null;
}

/** What a mouse's side buttons do on a page: the fourth goes back, the fifth forward. */
export function pageMouseFor(e: { button: number }): 'back' | 'forward' | null {
  return e.button === 3 ? 'back' : e.button === 4 ? 'forward' : null;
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
 * Forward again, to the page Back just left; says whether there was one. It presses the Forward button of the page
 * that shows (`data-forward`), so it does exactly what the button does.
 */
export function pageForward(): boolean {
  const forth = document.querySelector(ACTIVE)?.querySelector<HTMLButtonElement>('[data-forward]');
  if (!shown(forth) || forth.disabled) return false;
  forth.click();
  return true;
}

/**
 * Runs the pages' keys on the window, and a mouse's back and forward buttons. Back is `pageBack`: the Back button
 * of the page that shows, else `onRootBack` (for Esc and Backspace only), else the key is left alone.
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
      // A keyboard's own Forward key.
      const action = e.key === 'BrowserForward' && !e.ctrlKey && !e.altKey && !e.metaKey ? 'forward' : pageKeyFor(e);
      if (!action) return;
      if (action === 'back') {
        // Alt+← only goes back: the menu of a first page in Big Picture is Esc's.
        if (pageBack(e.altKey ? undefined : rootBack.current)) e.preventDefault();
        return;
      }
      if (action === 'forward') {
        if (pageForward()) e.preventDefault();
        return;
      }
      const field = document.querySelector(ACTIVE)?.querySelector<HTMLInputElement>('.mp-search input');
      if (!shown(field) || field.disabled) return;
      // The key is not typed into the field.
      e.preventDefault();
      field.focus();
      field.select();
    };
    // A mouse's side buttons, wherever the pointer is; not under a dialog. A playing video takes Back itself.
    const onMouse = (e: MouseEvent) => {
      const action = pageMouseFor(e);
      if (!action || e.defaultPrevented || isBlockingOverlayOpen()) return;
      if (action === 'back' ? pageBack() : pageForward()) e.preventDefault();
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('mouseup', onMouse);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('mouseup', onMouse);
    };
  }, []);
}
