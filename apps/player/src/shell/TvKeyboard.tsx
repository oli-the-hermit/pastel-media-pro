import { useEffect, useRef, useState } from 'react';
import { enterSpatialControl, OnScreenKeyboard, padInUse, setSpatialState, SPATIAL_ENTER_EVENT, spatialStateOf } from '@pastel-studio/react';

type Field = HTMLInputElement | HTMLTextAreaElement;

/** The fields the keyboard writes in: text. A date, a colour or a file has a picker of its own. */
const TEXT_TYPES = new Set(['text', 'search', 'password', 'email', 'url', 'tel', 'number']);

/** The field an event came from, when it can be typed in. */
export function fieldOf(target: EventTarget | null): Field | null {
  const field = target instanceof HTMLTextAreaElement || (target instanceof HTMLInputElement && TEXT_TYPES.has(target.type)) ? target : null;
  // Not one of a dialog that is closing: nothing is typed there any more.
  return field && !field.disabled && !field.readOnly && !field.closest('[aria-hidden="true"], [inert]') ? field : null;
}

/**
 * Writes into a field as typing does. React keeps a field's value itself and listens for `input`: the value goes
 * in through the element's own setter, under React's, and the event tells the page.
 */
export function typeInto(field: Field, value: string): void {
  const kind = field instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(kind, 'value')?.set?.call(field, value);
  field.dispatchEvent(new Event('input', { bubbles: true }));
}

/**
 * Big Picture's keyboard (Plan 8, Round N): a remote and a controller have no keys to type with. When the arrows
 * stopped on a field and OK (Enter, a controller's A) goes into it, the design system says so
 * (`SPATIAL_ENTER_EVENT`), and the keyboard comes up over the bottom of the window. What is typed goes into the
 * field at once, so a search finds as it is typed. Its Done key (or Esc, B) puts it away: the focus is on the
 * field again, and the arrows go on from there. A field reached with Tab or a click never brings it up.
 *
 * A field that takes the focus by itself while a remote or a controller is in use (a dialog that opens on its
 * name) is gone into at once: nothing else there could type in it.
 *
 * It stands last in the window (`App`), so it is over a dialog whose field it types in. While it is up it keeps
 * the focus: when the field takes it again (a dialog that gives its first field the focus a moment after it
 * opens), the keyboard takes it back; when something else does (a click beside it), the keyboard is put away.
 */
export function TvKeyboard() {
  const [field, setField] = useState<Field | null>(null);
  const [value, setValue] = useState('');
  const keyboard = useRef<HTMLDivElement>(null);
  /** False from the moment it is put away: the field gets the focus back then. */
  const up = useRef(false);

  useEffect(() => {
    if (!field) return;
    up.current = true;
    const onFocus = (e: FocusEvent) => {
      const to = e.target as Node | null;
      if (!up.current || !to || keyboard.current?.contains(to)) return;
      if (to === field) keyboard.current?.querySelector<HTMLElement>('button[tabindex="0"]')?.focus({ preventScroll: true, focusVisible: true } as FocusOptions);
      else setField(null);
    };
    document.addEventListener('focusin', onFocus);
    return () => document.removeEventListener('focusin', onFocus);
  }, [field]);

  useEffect(() => {
    const onEnter = (e: Event) => {
      const to = fieldOf(e.target);
      if (!to) return;
      setValue(to.value);
      setField(to);
    };
    // The arrows mark the field they stop on right after they give it the focus: looked at a moment later.
    let timer = 0;
    const onFocus = (e: FocusEvent) => {
      const to = fieldOf(e.target);
      if (!to || !padInUse()) return;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        if (document.activeElement === to && spatialStateOf(to) === null && padInUse()) enterSpatialControl(to);
      });
    };
    document.addEventListener(SPATIAL_ENTER_EVENT, onEnter);
    document.addEventListener('focusin', onFocus);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener(SPATIAL_ENTER_EVENT, onEnter);
      document.removeEventListener('focusin', onFocus);
    };
  }, []);

  if (!field) return null;
  const done = () => {
    up.current = false;
    setField(null);
    if (!field.isConnected) return;
    field.focus({ preventScroll: true, focusVisible: true } as FocusOptions);
    // The arrows stopped on it, as before the keyboard: they go on to what is next to it.
    setSpatialState(field, 'passing');
  };
  return (
    <OnScreenKeyboard
      ref={keyboard}
      value={value}
      onChange={(next) => {
        setValue(next);
        if (field.isConnected) typeInto(field, next);
      }}
      onDone={done}
      placeholder={field.placeholder || field.getAttribute('aria-label') || undefined}
      masked={field.type === 'password'}
      maxLength={field.maxLength > 0 ? field.maxLength : undefined}
    />
  );
}
