import { render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Problem } from './Problem';

describe('What went wrong in a dialog', () => {
  const seen = vi.fn();
  const own = Element.prototype.scrollIntoView;
  beforeEach(() => {
    seen.mockClear();
    Element.prototype.scrollIntoView = seen;
  });
  afterEach(() => {
    Element.prototype.scrollIntoView = own;
  });

  it('shows nothing while nothing went wrong', () => {
    render(<Problem>{''}</Problem>);
    expect(screen.queryByRole('alert')).toBeNull();
    expect(seen).not.toHaveBeenCalled();
  });

  it('says it, and brings the line into view each time it changes', () => {
    const { rerender } = render(<Problem>That could not be saved</Problem>);
    expect(screen.getByRole('alert').textContent).toBe('That could not be saved');
    expect(seen).toHaveBeenCalledTimes(1);
    // The next try clears it, and its failure is brought into view again
    rerender(<Problem>{''}</Problem>);
    rerender(<Problem>That could not be saved</Problem>);
    expect(seen).toHaveBeenCalledTimes(2);
  });
});
