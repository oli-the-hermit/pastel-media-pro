import { createContext, useContext, type ReactNode } from 'react';
import { HistoryNav } from '@pastel-studio/react';
import { strings } from '../strings';

/** The keys that go back and forth, as the tooltips print them; `shell/pageKeys.ts` runs them. */
export const BACK_KEYS = 'Alt+←';
export const FORWARD_KEYS = 'Alt+→';

/**
 * The pages a page is one of, where they can be gone forth through again (`useTitles`): `forward` returns to the
 * page Back just left, when there is one. Without it (Music, a playlist) a page only goes back.
 */
export const PageHistory = createContext<{ forward?: () => void } | null>(null);

/**
 * Back and Forward, in the same place on every page opened over another (ux.md §6, 2026-12-10): a strip at the page's
 * top left that stays while the page scrolls. Back is a chevron with the name of where it goes; it carries `data-back`,
 * which Esc, Backspace, a controller's B and Big Picture's bar press. Forward shows where the pages keep what was left.
 * `inline` is the pair without the strip, for a page whose toolbar card already stays in view; `bare` is the pair
 * alone as two chevrons, for the start of a first page's line.
 */
export function PageNav({ backLabel, onBack, onForward, autoFocus = true, inline = false, bare = false, children }: {
  /** Where Back goes. On a bare pair it is only said in the tooltip. */
  backLabel?: string;
  /** Without it Back can't be pressed (a first page). */
  onBack?: () => void;
  /** Goes forth; by default the one of the pages this page is of. */
  onForward?: () => void;
  /** The page opens with the focus on Back (not with a remote, which starts on Play). */
  autoFocus?: boolean;
  inline?: boolean;
  bare?: boolean;
  /** After the pair, on the same line: a search that adds to the page. */
  children?: ReactNode;
}) {
  const history = useContext(PageHistory);
  const forth = onForward ?? history?.forward;
  const nav = (
    <HistoryNav
      size="sm"
      backLabel={bare ? undefined : backLabel}
      onBack={onBack}
      onForward={forth}
      forward={bare || history !== null}
      backShortcut={BACK_KEYS}
      forwardShortcut={FORWARD_KEYS}
      backProps={onBack ? { autoFocus: autoFocus && !bare, 'data-back': true } : undefined}
      forwardProps={forth ? { 'data-forward': true } : undefined}
      labels={bare && backLabel ? { back: strings.nav.backTo(backLabel) } : undefined}
    />
  );
  if (bare || inline) return nav;
  return (
    <div className="mp-page-nav">
      {nav}
      {children}
    </div>
  );
}
