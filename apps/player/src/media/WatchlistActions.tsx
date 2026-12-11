import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from 'react';
import { ConfirmModal, IconPlus, Modal, type MenuItem } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { NameForm } from './NameForm';
import { addToWatchlist, createWatchlist, deleteWatchlist, setWatchItems, updateWatchlist, useWatchlists, type WatchItem, type Watchlist } from './watchlists';

/** The dialogs any page can open: a new watchlist (with a title to put in it), a watchlist's name, and deleting one. */
interface Dialogs {
  create: (item?: WatchItem) => void;
  edit: (list: Watchlist) => void;
  remove: (list: Watchlist) => void;
}

const Ctx = createContext<Dialogs>({ create: () => {}, edit: () => {}, remove: () => {} });
export const useWatchlistDialogs = () => useContext(Ctx);

/** Holds the watchlists' dialogs for the whole window, so a title's page anywhere can open them. */
export function WatchlistDialogs({ children }: { children: ReactNode }) {
  const notify = useNotify();
  const [form, setForm] = useState<{ list?: Watchlist; item?: WatchItem } | null>(null);
  const [removing, setRemoving] = useState<Watchlist | null>(null);
  const dialogs = useMemo<Dialogs>(() => ({ create: (item) => setForm({ item }), edit: (list) => setForm({ list }), remove: setRemoving }), []);
  const failed = (e: unknown) => notify(strings.playlists.failed(String(e)), 'error');
  // The dialog closes once the list is kept; a failure is the form's to say, and it stays open.
  const submit = async (name: string, description: string) => {
    if (!form) return;
    const { list, item } = form;
    if (list) await updateWatchlist(list.id, name, description);
    else {
      const made = await createWatchlist(name, description, item ? [item] : []);
      if (item) notify(strings.watchlists.added(made.name), 'success');
    }
    setForm(null);
  };
  return (
    <Ctx.Provider value={dialogs}>
      {children}
      <Modal isOpen={form !== null} title={form?.list ? strings.watchlists.editTitle : strings.watchlists.newTitle} onClose={() => setForm(null)}>
        {form ? (
          <NameForm
            name={form.list?.name}
            description={form.list?.description ?? ''}
            example={form.list ? undefined : strings.watchlists.example}
            action={form.list ? strings.playlists.save : strings.playlists.create}
            onSubmit={submit}
            onCancel={() => setForm(null)}
          />
        ) : undefined}
      </Modal>
      <Modal isOpen={removing !== null} title={strings.watchlists.deleteTitle} onClose={() => setRemoving(null)} dismissible>
        {removing ? (
          <ConfirmModal
            message={strings.watchlists.deleteMessage(removing.name)}
            onConfirm={() => void deleteWatchlist(removing.id).catch(failed)}
            onClose={() => setRemoving(null)}
          />
        ) : undefined}
      </Modal>
    </Ctx.Provider>
  );
}

/** The watchlists as a menu's rows: those the title is in are ticked, and picking one puts it in or takes it out. */
export function useWatchlistItems(): (item: WatchItem) => MenuItem[] {
  const lists = useWatchlists();
  const dialogs = useWatchlistDialogs();
  const notify = useNotify();
  return useCallback(
    (item) => {
      const failed = (e: unknown) => notify(strings.playlists.failed(String(e)), 'error');
      const is = (x: WatchItem) => x.kind === item.kind && x.key === item.key;
      return [
        { key: 'new', label: strings.watchlists.newMenu, icon: <IconPlus size={16} />, onSelect: () => dialogs.create(item) },
        ...(lists.length > 0 ? [{ key: 'divider', divider: true as const }] : []),
        ...lists.map((w) => {
          const inside = w.items.some(is);
          return {
            key: `watchlist-${w.id}`,
            label: w.name,
            checked: inside,
            onSelect: () =>
              void (inside
                ? setWatchItems(w.id, w.items.filter((x) => !is(x))).then(() => notify(strings.watchlists.removed(w.name), 'info'))
                : addToWatchlist(w.id, item).then(() => notify(strings.watchlists.added(w.name), 'success'))
              ).catch(failed),
          };
        }),
      ];
    },
    [lists, dialogs, notify],
  );
}
