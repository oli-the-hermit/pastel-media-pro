import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { NotifyContext } from '../shell/notify';
import { strings } from '../strings';
import type { EditChange, EditState, EditWhat } from './corrections';
import { EditDialog, type EditTarget } from './EditDialog';

const calls = vi.hoisted(() => ({ get: vi.fn(), save: vi.fn() }));
vi.mock('./corrections', async (original) => ({
  ...(await original<typeof import('./corrections')>()),
  editGet: (what: EditWhat) => calls.get(what) as Promise<EditState>,
  editSave: (what: EditWhat, changes: EditChange[]) => calls.save(what, changes) as Promise<void>,
}));

const field = (value: string, automatic = value, own = false) => ({ value, automatic, own });

const FILM: EditState = {
  fields: {
    title: field('Fuego contra fuego', 'Heat', true),
    original_title: field('Heat'),
    year: field('1995'),
    tagline: field('A Los Angeles crime saga'),
    overview: field('A thief and a detective.'),
    certification: field('R'),
  },
  categories: { value: ['crime', 'drama'], automatic: ['crime', 'drama'], own: false, choices: ['action', 'crime', 'drama', 'thriller'] },
};
const EPISODE: EditState = { fields: { episode_name: field('Secrets'), episode_overview: field('') }, categories: null };

const heat: EditTarget = { kind: 'movie', key: 'D:\\Films\\Heat.mkv', name: 'Fuego contra fuego' };

function open(target: EditTarget, state: EditState) {
  calls.get.mockResolvedValue(state);
  calls.save.mockResolvedValue(undefined);
  const notify = vi.fn();
  const onClose = vi.fn();
  render(
    <NotifyContext.Provider value={notify}>
      <EditDialog target={target} onClose={onClose} />
    </NotifyContext.Provider>,
  );
  return { user: userEvent.setup(), notify, onClose };
}

const lockOf = (label: string) => screen.getByLabelText(label).closest('.ps-field')!.querySelector('.ps-field-lock') as HTMLElement;
const save = () => screen.getByRole('button', { name: strings.edit.save });

describe('Edit details', () => {
  beforeEach(() => {
    calls.get.mockReset();
    calls.save.mockReset();
  });

  it('shows each field, marks the person’s own, and says what the automatic value is', async () => {
    open(heat, FILM);
    const title = (await screen.findByLabelText(strings.edit.fields.title)) as HTMLInputElement;
    expect(calls.get).toHaveBeenCalledWith({ kind: 'movie', key: heat.key });
    expect(title.value).toBe('Fuego contra fuego');
    expect(within(lockOf(strings.edit.fields.title)).getByText(strings.edit.own)).toBeTruthy();
    expect(screen.getByText(strings.edit.automatic('Heat'))).toBeTruthy();
    // A field that is as it was found says nothing
    expect(lockOf(strings.edit.fields.year).textContent).toBe('');
    expect((screen.getByLabelText(strings.edit.fields.overview) as HTMLTextAreaElement).value).toBe('A thief and a detective.');
    // Nothing changed yet: nothing to save
    expect(save()).toHaveProperty('disabled', true);
  });

  it('saves only what changed, and what is typed becomes the person’s own', async () => {
    const { user, notify, onClose } = open(heat, FILM);
    const tagline = await screen.findByLabelText(strings.edit.fields.tagline);
    await user.clear(tagline);
    await user.type(tagline, 'Mine');
    expect(within(lockOf(strings.edit.fields.tagline)).getByText(strings.edit.own)).toBeTruthy();
    await user.click(screen.getByRole('checkbox', { name: /Thriller/ }));
    await user.click(save());
    expect(calls.save).toHaveBeenCalledWith({ kind: 'movie', key: heat.key }, [
      { field: 'tagline', value: 'Mine' },
      { field: 'categories', value: ['crime', 'drama', 'thriller'] },
    ]);
    expect(notify).toHaveBeenCalledWith(strings.edit.saved, 'success');
    expect(onClose).toHaveBeenCalled();
  });

  it('lets go of a field with Use automatic, and of all of them at once', async () => {
    const { user } = open(heat, FILM);
    const title = (await screen.findByLabelText(strings.edit.fields.title)) as HTMLInputElement;
    await user.click(within(lockOf(strings.edit.fields.title)).getByRole('button', { name: strings.edit.useAutomatic }));
    expect(title.value).toBe('Heat');
    expect(lockOf(strings.edit.fields.title).textContent).toBe('');
    await user.click(save());
    expect(calls.save).toHaveBeenLastCalledWith(expect.anything(), [{ field: 'title', value: null }]);
  });

  it('offers Use automatic for all only while something is the person’s own', async () => {
    const { user } = open(heat, FILM);
    await screen.findByLabelText(strings.edit.fields.title);
    await user.type(screen.getByLabelText(strings.edit.fields.year), '{Backspace}6');
    await user.click(screen.getByRole('button', { name: strings.edit.allAutomatic }));
    expect((screen.getByLabelText(strings.edit.fields.year) as HTMLInputElement).value).toBe('1995');
    expect(screen.queryByRole('button', { name: strings.edit.allAutomatic })).toBeNull();
    await user.click(save());
    // The year is as it was, so only the title is let go of
    expect(calls.save).toHaveBeenLastCalledWith(expect.anything(), [{ field: 'title', value: null }]);
  });

  it('typing the automatic value back, or emptying a title, is automatic again; a year must be one', async () => {
    const { user } = open(heat, FILM);
    const year = await screen.findByLabelText(strings.edit.fields.year);
    await user.type(year, '{Backspace}');
    expect(screen.getByText(strings.edit.yearError)).toBeTruthy();
    expect(save()).toHaveProperty('disabled', true);
    await user.type(year, '5');
    expect(lockOf(strings.edit.fields.year).textContent).toBe('');
    await user.clear(screen.getByLabelText(strings.edit.fields.title));
    expect(lockOf(strings.edit.fields.title).textContent).toBe('');
    await user.click(save());
    expect(calls.save).toHaveBeenLastCalledWith(expect.anything(), [{ field: 'title', value: null }]);
  });

  it('an episode has its name and description, and no categories', async () => {
    const { user } = open({ kind: 'episode', key: 'D:\\Dark\\Dark.S01E01.mkv', name: '1. Secrets' }, EPISODE);
    const name = await screen.findByLabelText(strings.edit.fields.episode_name);
    expect(screen.queryByLabelText(strings.edit.fields.year)).toBeNull();
    expect(screen.queryByText(strings.edit.categories)).toBeNull();
    await user.clear(name);
    await user.type(name, 'Geheimnisse');
    await user.click(save());
    expect(calls.save).toHaveBeenCalledWith({ kind: 'episode', key: 'D:\\Dark\\Dark.S01E01.mkv' }, [{ field: 'episode_name', value: 'Geheimnisse' }]);
  });

  it('says a failed save in the dialog, which stays open with what was typed', async () => {
    const { user, notify, onClose } = open(heat, FILM);
    const tagline = (await screen.findByLabelText(strings.edit.fields.tagline)) as HTMLInputElement;
    await user.clear(tagline);
    await user.type(tagline, 'Mine');
    calls.save.mockRejectedValueOnce('locked');
    await user.click(save());
    expect((await screen.findByRole('alert')).textContent).toBe(strings.match.failed('locked'));
    expect(notify).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    expect(tagline.value).toBe('Mine');
    // The next try works: nothing is said any more
    await user.click(save());
    expect(notify).toHaveBeenCalledWith(strings.edit.saved, 'success');
    expect(onClose).toHaveBeenCalled();
  });

  it('names the title under the dialog’s own, and Escape does not close a form', async () => {
    const { user, onClose } = open(heat, FILM);
    const dialog = await screen.findByRole('dialog', { name: strings.edit.title });
    expect(dialog.getAttribute('aria-describedby')).toBeTruthy();
    expect(document.getElementById(dialog.getAttribute('aria-describedby')!)?.textContent).toBe(heat.name);
    await user.keyboard('{Escape}');
    expect(onClose).not.toHaveBeenCalled();
  });

  it('says so when the details can’t be read or saved', async () => {
    calls.get.mockRejectedValue('gone');
    render(<EditDialog target={heat} onClose={() => {}} />);
    expect(await screen.findByText(strings.edit.failed)).toBeTruthy();
  });

  it('reads the details again on Try again', async () => {
    calls.get.mockRejectedValueOnce('gone');
    calls.get.mockResolvedValue(FILM);
    render(<EditDialog target={heat} onClose={() => {}} />);
    await userEvent.click(await screen.findByRole('button', { name: strings.tryAgain }));
    expect(((await screen.findByLabelText(strings.edit.fields.title)) as HTMLInputElement).value).toBe('Fuego contra fuego');
    expect(calls.get).toHaveBeenCalledTimes(2);
  });
});
