import { useCallback, useEffect, useRef, useState, type ReactNode, type Ref } from 'react';
import { Popover, useSpatialFocus } from '@pastel-studio/react';

/** What the button that opens a panel takes. */
export interface PanelButtonProps {
  ref: Ref<HTMLButtonElement>;
  onClick: () => void;
  'aria-haspopup': 'dialog';
  'aria-expanded': boolean;
}

/**
 * A button that opens a small panel under itself (the notifications, how titles are shown). The panel takes the
 * focus, the arrow keys walk it, and Esc gives the focus back to the button.
 */
export function PanelButton({ label, className, button, children, onOpenChange }: {
  /** The panel's name. */
  label: string;
  className?: string;
  button: (props: PanelButtonProps) => ReactNode;
  /** The panel; `close` closes it and gives the focus back. */
  children: (close: () => void) => ReactNode;
  onOpenChange?: (open: boolean) => void;
}) {
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const arrows = useSpatialFocus();
  const show = (to: boolean) => {
    setOpen(to);
    onOpenChange?.(to);
  };
  const close = () => {
    show(false);
    anchor.current?.focus();
  };
  return (
    <>
      {button({ ref: anchor, onClick: () => show(!open), 'aria-haspopup': 'dialog', 'aria-expanded': open })}
      <Popover open={open} anchorRef={anchor} align="end" matchWidth={false} role="dialog" ariaLabel={label} className={className} onClose={() => show(false)} onEscape={close}>
        <Panel arrows={arrows}>{children(close)}</Panel>
      </Popover>
    </>
  );
}

function Panel({ arrows, children }: { arrows: ReturnType<typeof useSpatialFocus>; children: ReactNode }) {
  const panel = useRef<HTMLDivElement>(null);
  const first = useCallback(() => {
    const el = panel.current;
    if (el && !el.contains(document.activeElement)) (el.querySelector<HTMLElement>('button:not(:disabled, [tabindex="-1"]), input') ?? el).focus({ preventScroll: true });
  }, []);
  // Once it has its place: until then it is not seen, and can't take the focus.
  useEffect(() => {
    const timer = window.setTimeout(first);
    return () => window.clearTimeout(timer);
  }, [first]);
  return (
    <div ref={panel} className="mp-panel" tabIndex={-1} {...arrows}>
      {children}
    </div>
  );
}
