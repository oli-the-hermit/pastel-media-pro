import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { Button, IconMusic } from '@pastel-studio/react';
import { strings } from '../strings';
import { Failed, Nothing, Reading } from './States';

describe('What shows in place of what is not there', () => {
  it('nothing here yet: an icon, the line that says what is missing, a sentence and the one action', async () => {
    const add = vi.fn();
    const { container } = render(
      <Nothing icon={<IconMusic />} title="No music yet" action={<Button onClick={add}>Add a folder</Button>}>
        Your albums will live here.
      </Nothing>,
    );
    expect(container.querySelector('.ps-empty-state-icon svg')).toBeTruthy();
    expect(container.querySelector('.ps-empty-state-title')?.textContent).toBe('No music yet');
    expect(screen.getByText('Your albums will live here.')).toBeTruthy();
    await userEvent.click(screen.getByRole('button', { name: 'Add a folder' }));
    expect(add).toHaveBeenCalledTimes(1);
  });

  it('nothing here yet, with only its line: no empty room is kept under it', () => {
    const { container } = render(<Nothing icon={<IconMusic />} title="Nothing found" />);
    expect(container.querySelector('.ps-empty-state-text')).toBeNull();
  });

  it('as all a page shows: the large figure, with the action under the words', () => {
    const { container } = render(
      <Nothing size="page" icon={<IconMusic />} title="No music yet" action={<Button>Add a folder</Button>}>
        Your albums will live here.
      </Nothing>,
    );
    expect(container.querySelector('.ps-empty-state--page')).toBeTruthy();
    expect(container.querySelector('.ps-empty-state-actions button')?.textContent).toBe('Add a folder');
  });

  it('reading: a spinner over the words', () => {
    render(<Reading>Reading your library…</Reading>);
    expect(screen.getByRole('status')).toBeTruthy();
    expect(screen.getByText('Reading your library…')).toBeTruthy();
  });

  it('failed: says what failed, and offers Try again only where it can help', async () => {
    const again = vi.fn();
    const { rerender } = render(<Failed onRetry={again}>This file could not be read.</Failed>);
    expect(screen.getByRole('alert').textContent).toBe('This file could not be read.');
    await userEvent.click(screen.getByRole('button', { name: strings.tryAgain }));
    expect(again).toHaveBeenCalledTimes(1);
    rerender(<Failed>This file could not be read.</Failed>);
    expect(screen.queryByRole('button', { name: strings.tryAgain })).toBeNull();
  });
});
