import { renderHook } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { pageBack, pageForward, pageKeyFor, pageMouseFor, usePageKeys } from './pageKeys';
import type { KeyLike } from './shortcuts';

afterEach(() => {
  document.body.innerHTML = '';
});

function key(k: string, target: EventTarget | null = document.body, mods: Partial<KeyLike> = {}): KeyLike {
  return { key: k, ctrlKey: false, altKey: false, metaKey: false, target, ...mods };
}

function el(html: string): HTMLElement {
  document.body.innerHTML = html;
  return document.body.querySelector<HTMLElement>('[data-t]')!;
}

/** Presses a key on an element (the page when none is given); false when the page's keys used it. */
const press = (k: string, on: Element = document.body) => on.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));

describe('pageKeyFor', () => {
  it('goes back with Esc and Backspace, and to the search with a slash', () => {
    expect(pageKeyFor(key('Escape'))).toBe('back');
    expect(pageKeyFor(key('Backspace'))).toBe('back');
    expect(pageKeyFor(key('/'))).toBe('search');
    expect(pageKeyFor(key('Escape', el('<button data-t>Play</button>')))).toBe('back');
    expect(pageKeyFor(key('a'))).toBeNull();
    expect(pageKeyFor(key('Enter'))).toBeNull();
  });

  it('does nothing while typing, in a dialog, in a menu or in a list of choices', () => {
    for (const html of [
      '<input data-t />',
      '<textarea data-t></textarea>',
      '<select data-t></select>',
      '<div contenteditable="true" data-t></div>',
      '<div role="dialog"><button data-t>OK</button></div>',
      '<div role="menu"><button role="menuitem" data-t>Rename</button></div>',
      '<div role="listbox"><div role="option" tabindex="0" data-t>One</div></div>',
    ]) {
      const target = el(html);
      for (const k of ['Escape', 'Backspace', '/']) expect(pageKeyFor(key(k, target))).toBeNull();
    }
  });

  it('goes back and forward with Alt and an arrow, from a field too, and not in a dialog or a menu', () => {
    const alt = { altKey: true };
    expect(pageKeyFor(key('ArrowLeft', document.body, alt))).toBe('back');
    expect(pageKeyFor(key('ArrowRight', document.body, alt))).toBe('forward');
    expect(pageKeyFor(key('ArrowLeft', el('<input data-t />'), alt))).toBe('back');
    expect(pageKeyFor(key('ArrowRight', el('<div role="dialog"><button data-t>OK</button></div>'), alt))).toBeNull();
    expect(pageKeyFor(key('ArrowLeft', el('<div role="menu"><button role="menuitem" data-t>Rename</button></div>'), alt))).toBeNull();
    // The arrows alone move the focus, and with Ctrl too they are the system's.
    expect(pageKeyFor(key('ArrowLeft'))).toBeNull();
    expect(pageKeyFor(key('ArrowLeft', document.body, { altKey: true, ctrlKey: true }))).toBeNull();
    expect(pageKeyFor(key('ArrowUp', document.body, alt))).toBeNull();
  });

  it('reads a mouse’s side buttons as back and forward', () => {
    expect(pageMouseFor({ button: 3 })).toBe('back');
    expect(pageMouseFor({ button: 4 })).toBe('forward');
    expect(pageMouseFor({ button: 0 })).toBeNull();
    expect(pageMouseFor({ button: 1 })).toBeNull();
  });

  it('leaves the keys with Ctrl, Alt or the Windows key to the system', () => {
    expect(pageKeyFor(key('Backspace', document.body, { ctrlKey: true }))).toBeNull();
    expect(pageKeyFor(key('Escape', document.body, { altKey: true }))).toBeNull();
    expect(pageKeyFor(key('/', document.body, { metaKey: true }))).toBeNull();
  });
});

describe('usePageKeys', () => {
  const pages = (active: string, idle = '') => {
    document.body.innerHTML = `<section data-mp-page="active">${active}</section><section data-mp-page="idle">${idle}</section>`;
  };

  it('presses the Back button of the page that shows', () => {
    renderHook(() => usePageKeys());
    pages('<button data-back>All films</button><button id="other">Play</button>', '<button data-back id="hidden">Back</button>');
    const back = vi.fn();
    const hidden = vi.fn();
    document.querySelector('[data-mp-page="active"] [data-back]')!.addEventListener('click', back);
    document.getElementById('hidden')!.addEventListener('click', hidden);
    expect(press('Escape')).toBe(false);
    expect(press('Backspace', document.getElementById('other')!)).toBe(false);
    expect(back).toHaveBeenCalledTimes(2);
    expect(hidden).not.toHaveBeenCalled();
  });

  it('goes back and forward with Alt and an arrow, the Forward key and a mouse’s side buttons', () => {
    const rootBack = vi.fn(() => true);
    renderHook(() => usePageKeys(rootBack));
    pages('<button data-back>Alien</button><button data-forward aria-label="Forward"></button>', '<button data-forward id="hidden"></button>');
    const [back, forward, hidden] = [vi.fn(), vi.fn(), vi.fn()];
    document.querySelector('[data-mp-page="active"] [data-back]')!.addEventListener('click', back);
    document.querySelector('[data-mp-page="active"] [data-forward]')!.addEventListener('click', forward);
    document.getElementById('hidden')!.addEventListener('click', hidden);
    const alt = (k: string) => document.body.dispatchEvent(new KeyboardEvent('keydown', { key: k, altKey: true, bubbles: true, cancelable: true }));
    const mouse = (button: number) => document.body.dispatchEvent(new MouseEvent('mouseup', { button, bubbles: true, cancelable: true }));
    expect(alt('ArrowLeft')).toBe(false);
    expect(alt('ArrowRight')).toBe(false);
    expect(press('BrowserForward')).toBe(false);
    expect(mouse(3)).toBe(false);
    expect(mouse(4)).toBe(false);
    // The main button is no way back.
    expect(mouse(0)).toBe(true);
    expect(back).toHaveBeenCalledTimes(2);
    expect(forward).toHaveBeenCalledTimes(3);
    expect(hidden).not.toHaveBeenCalled();
    expect(pageForward()).toBe(true);

    // Nothing ahead (no such button, or one that can't be pressed) and nothing to go back to: the keys are left
    // alone, and Big Picture's menu of a first page stays Esc's.
    pages('<button data-forward disabled></button>');
    expect(alt('ArrowRight')).toBe(true);
    expect(alt('ArrowLeft')).toBe(true);
    expect(mouse(3)).toBe(true);
    expect(pageForward()).toBe(false);
    expect(rootBack).not.toHaveBeenCalled();
  });

  it('goes one layer back with a remote’s Back key, wherever the focus is', () => {
    renderHook(() => usePageKeys());
    pages('<button data-back>All films</button>');
    const back = vi.fn();
    document.querySelector('[data-back]')!.addEventListener('click', back);
    // On the page it is the page's Back.
    expect(press('BrowserBack')).toBe(false);
    expect(back).toHaveBeenCalledTimes(1);
    // In a menu it is Esc for the menu, which the page's keys leave alone.
    document.querySelector('[data-mp-page="active"]')!.insertAdjacentHTML('beforeend', '<div role="menu"><button role="menuitem" id="item">Rename</button></div>');
    const item = document.getElementById('item')!;
    const seen: string[] = [];
    item.addEventListener('keydown', (e) => seen.push(e.key));
    item.focus();
    expect(press('BrowserBack', item)).toBe(false);
    expect(seen).toEqual(['BrowserBack', 'Escape']);
    expect(back).toHaveBeenCalledTimes(1);
  });

  it('leaves the key alone on a page with nothing open over it', () => {
    renderHook(() => usePageKeys());
    pages('<button>Play</button>', '<button data-back>Back</button>');
    expect(press('Escape')).toBe(true);
    expect(press('Backspace')).toBe(true);
  });

  it('hands Back on a page with nothing to go back to over, and uses the key only when it is taken', () => {
    const rootBack = vi.fn(() => true);
    const view = renderHook(({ taken }) => usePageKeys(taken), { initialProps: { taken: rootBack } });
    pages('<button id="other">Play</button>');
    expect(press('Escape')).toBe(false);
    expect(press('Backspace', document.getElementById('other')!)).toBe(false);
    // A remote's Back, and a controller's B, arrive as Esc.
    expect(press('BrowserBack')).toBe(false);
    expect(rootBack).toHaveBeenCalledTimes(3);
    // Not taken (the normal window): the key is left alone, as before.
    const left = vi.fn(() => false);
    view.rerender({ taken: left });
    expect(press('Escape')).toBe(true);
    expect(left).toHaveBeenCalledTimes(1);
    // With a Back button on the page, that is pressed and nothing is handed over.
    pages('<button data-back>All films</button>');
    expect(press('Escape')).toBe(false);
    expect(left).toHaveBeenCalledTimes(1);
  });

  it('leaves Back to a playing video, which goes back by itself', () => {
    const rootBack = vi.fn(() => true);
    renderHook(() => usePageKeys(rootBack));
    pages('<div class="mp-video"><button>Pause</button></div>');
    expect(press('Escape')).toBe(true);
    expect(press('BrowserBack')).toBe(false);
    expect(rootBack).not.toHaveBeenCalled();
  });

  it('does not go back when something else used the key, or from a Back button that is not shown', () => {
    renderHook(() => usePageKeys());
    pages('<div hidden><button data-back>Back</button></div><button id="other">Play</button>');
    const back = vi.fn();
    document.querySelector('[data-back]')!.addEventListener('click', back);
    expect(press('Escape')).toBe(true);
    document.querySelector('[hidden]')!.removeAttribute('hidden');
    // A selection that Esc leaves: its listener is on the document, before the window's.
    const used = (e: Event) => e.preventDefault();
    document.addEventListener('keydown', used);
    press('Escape');
    document.removeEventListener('keydown', used);
    expect(back).not.toHaveBeenCalled();
    press('Escape');
    expect(back).toHaveBeenCalledTimes(1);
  });

  it('goes back for a button as for the key', () => {
    pages('<button data-back>Back</button>');
    const back = vi.fn();
    document.querySelector('[data-back]')!.addEventListener('click', back);
    const root = vi.fn(() => true);
    expect(pageBack(root)).toBe(true);
    expect(back).toHaveBeenCalledTimes(1);
    expect(root).not.toHaveBeenCalled();
    // Nothing open over the page: the way out of Big Picture, when there is one.
    pages('<button>Play</button>');
    expect(pageBack(root)).toBe(true);
    expect(root).toHaveBeenCalledTimes(1);
    expect(pageBack(() => false)).toBe(false);
    expect(pageBack()).toBe(false);
    // A video goes back by itself.
    pages('<div class="mp-video"></div>');
    expect(pageBack(root)).toBe(false);
    expect(root).toHaveBeenCalledTimes(1);
  });

  it('puts the focus in the page’s search field with a slash, and types nothing into it', () => {
    renderHook(() => usePageKeys());
    pages('<div class="mp-search"><input value="heat" /></div><button id="other">Play</button>', '<div class="mp-search"><input id="hidden" /></div>');
    const field = document.querySelector<HTMLInputElement>('[data-mp-page="active"] input')!;
    expect(press('/', document.getElementById('other')!)).toBe(false);
    expect(document.activeElement).toBe(field);
    // What was there is selected, so typing starts a new search.
    expect([field.selectionStart, field.selectionEnd]).toEqual([0, 4]);
    // In the field the slash is a character like any other.
    expect(press('/', field)).toBe(true);
    expect(press('Backspace', field)).toBe(true);
  });

  it('leaves the slash alone on a page without a search field, and stops listening when it goes', () => {
    const { unmount } = renderHook(() => usePageKeys());
    pages('<button data-back>Back</button>');
    expect(press('/')).toBe(true);
    const back = vi.fn();
    document.querySelector('[data-back]')!.addEventListener('click', back);
    unmount();
    expect(press('Escape')).toBe(true);
    expect(back).not.toHaveBeenCalled();
  });
});
