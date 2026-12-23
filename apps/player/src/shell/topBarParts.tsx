import { createContext, useContext, type KeyboardEvent, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { moveSpatialFocus } from '@pastel-studio/react';

/**
 * The place in the window's top bar where the page that shows puts its parts (Streaming's sections), in place of the
 * title. `null` while the bar has no place for this page now: it is not the one that shows. Without a top bar of that
 * kind at all (Big Picture) there is no value, and a page draws its parts in itself.
 */
export const TopBarPlace = createContext<HTMLElement | null | undefined>(undefined);

/** Whether this page's parts stand in the top bar, not in the page. */
export const usePartsInTopBar = () => useContext(TopBarPlace) !== undefined;

// The bar is over the page: the arrow down goes into it, as from the first line of a page to the next.
const intoPage = (e: KeyboardEvent) => {
  const page = e.key === 'ArrowDown' ? document.querySelector<HTMLElement>('[data-mp-page="active"]') : null;
  if (!page) return;
  e.preventDefault();
  e.stopPropagation();
  moveSpatialFocus(page, 'down', e.target as Element);
};

/** A page's parts, drawn in the top bar while the page shows. */
export function InTopBar({ children }: { children: ReactNode }) {
  const place = useContext(TopBarPlace);
  if (!place) return null;
  return createPortal(
    <div className="mp-top-parts" onKeyDownCapture={intoPage}>
      {children}
    </div>,
    place,
  );
}
