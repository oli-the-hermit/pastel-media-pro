import { fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PAGES } from './pages';
import { TvBar } from './TvBar';

const bigPicture = vi.hoisted(() => ({ leave: vi.fn(() => Promise.resolve()) }));
vi.mock('./bigPicture', () => ({ leaveBigPicture: bigPicture.leave }));
vi.mock('../media/import/ImportQueue', () => ({ ImportIndicator: () => null }));

afterEach(() => {
  bigPicture.leave.mockClear();
});

function bar(over: Partial<React.ComponentProps<typeof TvBar>> = {}) {
  const props = { pages: PAGES, page: 'music' as const, onSelect: vi.fn(), onRootBack: vi.fn(() => true), onOpenHelp: vi.fn(), ...over };
  const view = render(
    <>
      <TvBar {...props} />
      <section data-mp-page="active" />
    </>,
  );
  return { ...props, ...view, page: view.container.querySelector<HTMLElement>('[data-mp-page]')! };
}

describe('TvBar', () => {
  it('shows the sections, the one that is open marked, and opens another', () => {
    const { onSelect } = bar();
    const sections = screen.getByRole('navigation', { name: 'Main' });
    expect(Array.from(sections.querySelectorAll('[data-key]')).map((b) => b.textContent)).toEqual(['Player', 'Music', 'Streaming', 'Library', 'Subtitles']);
    expect(screen.getByRole('button', { name: 'Music' }).getAttribute('aria-current')).toBe('page');
    fireEvent.click(screen.getByRole('button', { name: 'Streaming' }));
    expect(onSelect).toHaveBeenCalledWith('streaming');
  });

  it('goes back as the page’s own Back button, and with none to Big Picture’s menu', () => {
    const { onRootBack, page } = bar();
    fireEvent.click(screen.getByRole('button', { name: 'Back' }));
    expect(onRootBack).toHaveBeenCalledTimes(1);
    // A title page is open: its Back button is pressed, and the menu stays away.
    const back = vi.fn();
    page.innerHTML = '<button data-back>All films</button>';
    page.querySelector('button')!.addEventListener('click', back);
    fireEvent.click(screen.getByRole('button', { name: 'Back' }));
    expect(back).toHaveBeenCalledTimes(1);
    expect(onRootBack).toHaveBeenCalledTimes(1);
  });

  it('opens Help and leaves Big Picture', () => {
    const { onOpenHelp } = bar();
    fireEvent.click(screen.getByRole('button', { name: 'Help' }));
    expect(onOpenHelp).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: 'Leave Big Picture' }));
    expect(bigPicture.leave).toHaveBeenCalledTimes(1);
  });
});
