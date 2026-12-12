import type { HTMLAttributes, ReactNode } from 'react';
import { Button, EmptyState, IconWarning, Spinner } from '@pastel-studio/react';
import { strings } from '../strings';

/* What a page or a dialog shows in place of what it has not got (ux.md §6, revision 2026-12-12): nothing here yet,
   reading, and a reading that failed. All three are the design system's `EmptyState` with its icon and title. */

/**
 * Nothing here yet: an icon, the one line that says what is missing, a sentence on what to do about it, and the one
 * action that fixes it.
 */
export function Nothing({ icon, title, children, action, size, ...rest }: {
  icon: ReactNode;
  title: string;
  /** What to do about it, in a sentence. */
  children?: ReactNode;
  /** The one action that fixes it: a primary button, or the two that add to the library. */
  action?: ReactNode;
  size?: 'md' | 'sm';
} & Omit<HTMLAttributes<HTMLDivElement>, 'title' | 'children'>) {
  const more = children != null && children !== '' ? children : undefined;
  return (
    <EmptyState size={size} icon={icon} title={title} {...rest}>
      {more !== undefined || action ? (
        <>
          {more}
          {action ? <div className="mp-empty-action">{action}</div> : undefined}
        </>
      ) : undefined}
    </EmptyState>
  );
}

/** While something is read: a spinner over the words, never the words alone. */
export function Reading({ children, size }: { children: string; size?: 'md' | 'sm' }) {
  return <EmptyState size={size} icon={<Spinner size={size === 'sm' ? 'md' : 'lg'} />} title={children} />;
}

/**
 * Said where something would otherwise read as empty when reading it failed: what failed, in words, and Try again
 * where trying again can help.
 */
export function Failed({ children, onRetry, size }: { children: string; onRetry?: () => void; size?: 'md' | 'sm' }) {
  return (
    <EmptyState size={size} icon={<IconWarning />} title={<span role="alert">{children}</span>}>
      {onRetry ? (
        <Button size="sm" onClick={onRetry}>
          {strings.tryAgain}
        </Button>
      ) : undefined}
    </EmptyState>
  );
}
