import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { strings } from '../strings';
import { NameForm } from './NameForm';

const p = strings.playlists;

describe('The one name form', () => {
  it('asks for a name only, or for a few words too', () => {
    const { unmount } = render(<NameForm action={p.create} onSubmit={() => Promise.resolve()} onCancel={() => {}} />);
    expect(screen.getByLabelText(p.name)).toHaveProperty('value', '');
    expect(screen.queryByLabelText(new RegExp(p.description))).toBeNull();

    unmount();
    render(<NameForm name="Rainy days" description="Slow ones" action={p.save} onSubmit={() => Promise.resolve()} onCancel={() => {}} />);
    expect(screen.getByLabelText(new RegExp(p.description))).toHaveProperty('value', 'Slow ones');
  });

  it('shows Cancel once something was typed, and saves nothing without a name', async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn(() => Promise.resolve());
    render(<NameForm action={p.create} onSubmit={onSubmit} onCancel={() => {}} />);
    expect(screen.queryByRole('button', { name: strings.review.cancel })).toBeNull();
    expect(screen.getByRole('button', { name: p.create })).toHaveProperty('disabled', true);

    await user.type(screen.getByLabelText(p.name), 'Night drives');
    expect(screen.getByRole('button', { name: strings.review.cancel })).toBeTruthy();
    await user.click(screen.getByRole('button', { name: p.create }));
    expect(onSubmit).toHaveBeenCalledWith('Night drives', '');
  });

  it('waits for its save: the button is off until the answer comes', async () => {
    const user = userEvent.setup();
    let done: () => void = () => {};
    const onSubmit = vi.fn(() => new Promise<void>((resolve) => (done = resolve)));
    render(<NameForm name="Old" action={p.save} onSubmit={onSubmit} onCancel={() => {}} />);
    await user.type(screen.getByLabelText(p.name), 'er');
    await user.click(screen.getByRole('button', { name: p.save }));
    expect(screen.getByRole('button', { name: p.save })).toHaveProperty('disabled', true);
    // A second Enter while it saves asks nothing twice.
    await user.type(screen.getByLabelText(p.name), '{Enter}');
    expect(onSubmit).toHaveBeenCalledTimes(1);

    done();
    await waitFor(() => expect(screen.getByRole('button', { name: p.save })).toHaveProperty('disabled', false));
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('says a failed save in the form, and stays', async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn(() => Promise.reject(new Error('disk full')));
    render(<NameForm action={p.create} onSubmit={onSubmit} onCancel={() => {}} />);
    await user.type(screen.getByLabelText(p.name), 'Night drives{Enter}');
    expect((await screen.findByRole('alert')).textContent).toBe(p.failed('Error: disk full'));
    expect(screen.getByLabelText(p.name)).toHaveProperty('value', 'Night drives');

    // The next try clears what was said.
    onSubmit.mockImplementationOnce(() => new Promise(() => {}));
    await user.click(screen.getByRole('button', { name: p.create }));
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('says a failure in the caller’s words when it has some', async () => {
    const user = userEvent.setup();
    render(
      <NameForm
        action={p.create}
        failure={(e) => (e instanceof Error && e.message === 'taken' ? strings.organise.taken : 'other')}
        onSubmit={() => Promise.reject(new Error('taken'))}
        onCancel={() => {}}
      />,
    );
    await user.type(screen.getByLabelText(p.name), 'Favourites{Enter}');
    expect((await screen.findByRole('alert')).textContent).toBe(strings.organise.taken);
  });
});
