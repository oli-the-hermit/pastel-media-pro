import { useEffect, useRef } from 'react';
import { FormError } from '@pastel-studio/react';

/**
 * What went wrong in a dialog, said above its buttons until the next try. The line brings itself into view: in a
 * tall dialog it would otherwise appear below what the person is looking at, and the failure would go unseen.
 */
export function Problem({ children }: { children: string }) {
  const line = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    if (children) line.current?.scrollIntoView?.({ block: 'center' });
  }, [children]);
  return children ? <FormError ref={line}>{children}</FormError> : null;
}
