import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { NotifyContext } from '../shell/notify';
import { strings } from '../strings';
import type { EditChange, EditState, MusicEditWhat } from './corrections';
import { MusicEditDialog, type MusicEditTarget } from './MusicEditDialog';

const calls = vi.hoisted(() => ({ get: vi.fn(), save: vi.fn() }));
vi.mock('./corrections', async (original) => ({
  ...(await original<typeof import('./corrections')>()),
  musicEditGet: (what: MusicEditWhat) => calls.get(what) as Promise<EditState>,
  musicEditSave: (what: MusicEditWhat, changes: EditChange[]) => calls.save(what, changes) as Promise<void>,
}));

const w = strings.music.edit;
const field = (value: string, automatic = value, own = false) => ({ value, automatic, own });
const state = (fields: EditState['fields']): EditState => ({ fields, categories: null });
const BOX: MusicEditTarget = { kind: 'album', key: 'a1', name: 'The Box, first part' };
const ALBUM = state({ title: field('The Box, first part'), artist: field('Ella'), year: field('1990'), disc: field('1'), genre: field('Jazz'), label: field('Verve') });

async function open(target: MusicEditTarget, read: EditState) {
  calls.get.mockResolvedValue(read);
  const notify = vi.fn();
  const onClose = vi.fn();
  const onSaved = vi.fn();
  render(
    <NotifyContext.Provider value={notify}>
      <MusicEditDialog target={target} onClose={onClose} onSaved={onSaved} />
    </NotifyContext.Provider>,
  );
  await screen.findByRole('button', { name: strings.edit.save });
  return { user: userEvent.setup(), notify, onClose, onSaved };
}
const input = (name: string) => screen.getByLabelText(w.fields[name]) as HTMLInputElement;
const save = () => screen.getByRole('button', { name: strings.edit.save }) as HTMLButtonElement;
const type = async (user: ReturnType<typeof userEvent.setup>, name: string, text: string) => {
  await user.clear(input(name));
  if (text) await user.type(input(name), text);
};

describe('Edit details in Music', () => {
  beforeEach(() => {
    calls.get.mockReset();
    calls.save.mockReset().mockResolvedValue(undefined);
  });

  it('puts a disc of a set into its album: the title and the disc, and nothing else, are saved', async () => {
    const { user, notify, onClose } = await open(BOX, ALBUM);
    expect(calls.get).toHaveBeenCalledWith({ kind: 'album', key: 'a1' });
    expect(screen.getByText(w.hints.album)).toBeTruthy();
    expect(save().disabled).toBe(true);
    await type(user, 'title', 'The Box');
    await type(user, 'disc', '2');
    expect(screen.getByText(strings.edit.automatic('The Box, first part'))).toBeTruthy();
    await user.click(save());
    expect(calls.save).toHaveBeenCalledWith({ kind: 'album', key: 'a1' }, [{ field: 'title', value: 'The Box' }, { field: 'disc', value: '2' }]);
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(notify).toHaveBeenCalledWith(strings.edit.saved, 'success');
  });

  it('has no disc to ask for on an album of several', async () => {
    const { disc: _, ...rest } = ALBUM.fields;
    await open(BOX, state(rest));
    expect(screen.queryByLabelText(w.fields.disc)).toBeNull();
    expect(input('year').value).toBe('1990');
  });

  it('takes no year or number that is none, and an empty one is the automatic one again', async () => {
    const { user } = await open(BOX, ALBUM);
    await type(user, 'disc', '0');
    expect(screen.getByText(w.numberError)).toBeTruthy();
    expect(save().disabled).toBe(true);
    await type(user, 'disc', '');
    await type(user, 'year', '19');
    expect(screen.getByText(strings.edit.yearError)).toBeTruthy();
    await type(user, 'year', '');
    expect(screen.queryByText(strings.edit.yearError)).toBeNull();
    expect(save().disabled).toBe(true);
    // No genre is an answer of its own
    await type(user, 'genre', '');
    await user.click(save());
    expect(calls.save).toHaveBeenCalledWith({ kind: 'album', key: 'a1' }, [{ field: 'genre', value: '' }]);
  });

  it('lets go of what the person wrote of a song, all of it at once', async () => {
    const song: MusicEditTarget = { kind: 'song', key: 't4', name: 'Carey' };
    const { user } = await open(song, state({ title: field('Carey, live', 'Carey', true), artist: field('Joni'), album: field('Azul', 'Blue', true), album_artist: field('Joni'), number: field('4'), disc: field(''), year: field('1971') }));
    expect(input('album').value).toBe('Azul');
    await user.click(screen.getByRole('button', { name: strings.edit.allAutomatic }));
    expect(input('title').value).toBe('Carey');
    await user.click(save());
    expect(calls.save).toHaveBeenCalledWith({ kind: 'song', key: 't4' }, [{ field: 'title', value: null }, { field: 'album', value: null }]);
  });

  it('renames an artist and tells the page the new name; a save that failed is said and the dialog stays', async () => {
    const { user, onSaved, onClose } = await open({ kind: 'artist', key: 'Joni Mitchel', name: 'Joni Mitchel' }, state({ name: field('Joni Mitchel') }));
    const dialog = within(screen.getByRole('dialog', { name: strings.edit.title }));
    await type(user, 'name', 'Joni Mitchell ');
    calls.save.mockRejectedValueOnce('no room');
    await user.click(save());
    expect((await dialog.findByRole('alert')).textContent).toBe(strings.match.failed('no room'));
    expect(onClose).not.toHaveBeenCalled();
    await user.click(save());
    await waitFor(() => expect(onSaved).toHaveBeenCalledWith({ name: 'Joni Mitchell' }));
  });
});
