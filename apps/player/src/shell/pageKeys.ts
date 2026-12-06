/**
 * The keys of every page, listed in Help: Esc and Backspace go back one layer, "/" goes to the page's search field.
 * Never while typing, in a dialog or a menu (Esc closes those), and never when something else already used the key
 * (a selection that Esc leaves). The arrow keys are the design system's (`useSpatialFocus`, on each page in `App`).
 */
import { useEffect } from 'react';
import { isBlockingOverlayOpen } from '@pastel-studio/react';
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
 * Runs the pages' keys on the window. Back presses the Back button of the page that shows (`data-back`), so the
 * key does exactly what the button does: the page under it shows, with the focus on the tile that was opened.
 * A page with nothing open over it has no such button, and the key is left alone.
 */
export function usePageKeys(): void {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || isBlockingOverlayOpen()) return;
      const action = pageKeyFor(e);
      if (!action) return;
      const page = document.querySelector(ACTIVE);
      if (action === 'back') {
        const back = page?.querySelector<HTMLElement>('[data-back]');
        if (!shown(back)) return;
        e.preventDefault();
        back.click();
        return;
      }
      const field = page?.querySelector<HTMLInputElement>('.mp-search input');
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
