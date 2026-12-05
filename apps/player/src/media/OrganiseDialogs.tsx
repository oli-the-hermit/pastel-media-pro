import { createContext, useContext, useMemo, useState, type FormEvent, type ReactNode } from 'react';
import { Button, Chip, ConfirmModal, Field, FormActions, IconLayers, IconTag, ListPickerPanel, Modal, TextButton, TextInput } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import {
  collectionsOf, createCollection, createLabel, deleteCollection, deleteLabel, hasLabel, inCollection, labelsOf, recentOf, renameLabel, setInCollection, setLabel, stateAcross, updateCollection,
  useOrganise,
  type Collection, type OrgTitle,
} from './organise';
import { videoName } from './streaming';

/**
 * The dialogs any page can open for a person's labels and collections: the two pickers (for one title or for a
 * selection), and a name to give, change or delete.
 */
interface Dialogs {
  labels: (titles: readonly OrgTitle[]) => void;
  collections: (titles: readonly OrgTitle[]) => void;
  newLabel: () => void;
  renameLabel: (name: string) => void;
  removeLabel: (name: string) => void;
  newCollection: () => void;
  renameCollection: (collection: Collection) => void;
  removeCollection: (collection: Collection) => void;
}

const none = () => {};
const Ctx = createContext<Dialogs>({ labels: none, collections: none, newLabel: none, renameLabel: none, removeLabel: none, newCollection: none, renameCollection: none, removeCollection: none });
export const useOrganiseDialogs = () => useContext(Ctx);

/** What a picker is for, in its title: the one title's name, or how many. */
const what = (titles: readonly OrgTitle[]) =>
  titles.length === 1 ? strings.organise.one(titles[0].series ? titles[0].series.title || strings.videos.unknownSeries : videoName(titles[0].video)) : strings.videos.titles(titles.length);

/** How many titles have each label, and are in each collection, as they are kept. */
function useCounts() {
  const org = useOrganise();
  return useMemo(() => {
    const [labels, collections] = [new Map<string, number>(), new Map<number, number>()];
    for (const t of org.tags) labels.set(t.label.toLocaleLowerCase(), (labels.get(t.label.toLocaleLowerCase()) ?? 0) + 1);
    for (const m of org.members) collections.set(m.collection, (collections.get(m.collection) ?? 0) + 1);
    return { labels, collections };
  }, [org]);
}

/** Labels for these titles: a tick is on, off, or part-way when some of them have it. A change is kept at once. */
function LabelsPicker({ titles, onClose }: { titles: readonly OrgTitle[]; onClose: () => void }) {
  const org = useOrganise();
  const counts = useCounts();
  const notify = useNotify();
  const trying = (work: Promise<unknown>) => void work.catch((e) => notify(strings.playlists.failed(String(e)), 'error'));
  return (
    <>
      <ListPickerPanel
        className="mp-series-picker"
        autoFocus
        label={strings.organise.findLabel}
        options={org.labels.map((l) => ({ value: l.name, label: l.name, meta: counts.labels.get(l.name.toLocaleLowerCase()) ?? 0 }))}
        recent={recentOf(org.labels).map((l) => l.name)}
        stateOf={(name) => stateAcross(titles, (t) => hasLabel(org, t, name))}
        onChange={(name, on) => trying(setLabel(titles, name, on))}
        onCreate={(name) => trying(setLabel(titles, name, true))}
      />
      <div className="mp-files-actions">
        <Button variant="primary" onClick={onClose}>
          {strings.organise.done}
        </Button>
      </div>
    </>
  );
}

function CollectionsPicker({ titles, onClose }: { titles: readonly OrgTitle[]; onClose: () => void }) {
  const org = useOrganise();
  const counts = useCounts();
  const notify = useNotify();
  const trying = (work: Promise<unknown>) => void work.catch((e) => notify(strings.playlists.failed(String(e)), 'error'));
  return (
    <>
      <ListPickerPanel
        className="mp-series-picker"
        autoFocus
        label={strings.organise.findCollection}
        options={org.collections.map((c) => ({ value: String(c.id), label: c.name, meta: counts.collections.get(c.id) ?? 0 }))}
        recent={recentOf(org.collections).map((c) => String(c.id))}
        stateOf={(id) => stateAcross(titles, (t) => inCollection(org, t, Number(id)))}
        onChange={(id, on) => trying(setInCollection(titles, Number(id), on))}
        onCreate={(name) => trying(createCollection(name).then((made) => setInCollection(titles, made.id, true)))}
      />
      <div className="mp-files-actions">
        <Button variant="primary" onClick={onClose}>
          {strings.organise.done}
        </Button>
      </div>
    </>
  );
}

/** One field: a name to give, or to change. */
function NameForm({ start = '', example, action, onSubmit, onCancel }: { start?: string; example?: string; action: string; onSubmit: (name: string) => void; onCancel: () => void }) {
  const [name, setName] = useState(start);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (name.trim()) onSubmit(name);
  };
  return (
    <form className="mp-form" onSubmit={submit}>
      <Field label={strings.playlists.name}>
        <TextInput value={name} onChange={(e) => setName(e.target.value)} placeholder={example} maxLength={80} required autoFocus />
      </Field>
      <FormActions dirty={name !== start} onCancel={onCancel} primaryLabel={action} primaryDisabled={!name.trim()} />
    </form>
  );
}

type Naming = { kind: 'label'; label?: string } | { kind: 'collection'; collection?: Collection };
type Removing = { kind: 'label'; label: string } | { kind: 'collection'; collection: Collection };

/** Holds the labels' and collections' dialogs for the whole window, so a tile's menu or a title's page anywhere can open them. */
export function OrganiseDialogs({ children }: { children: ReactNode }) {
  const notify = useNotify();
  const [picking, setPicking] = useState<{ of: 'labels' | 'collections'; titles: readonly OrgTitle[] } | null>(null);
  const [naming, setNaming] = useState<Naming | null>(null);
  const [removing, setRemoving] = useState<Removing | null>(null);
  const dialogs = useMemo<Dialogs>(
    () => ({
      labels: (titles) => titles.length > 0 && setPicking({ of: 'labels', titles }),
      collections: (titles) => titles.length > 0 && setPicking({ of: 'collections', titles }),
      newLabel: () => setNaming({ kind: 'label' }),
      renameLabel: (label) => setNaming({ kind: 'label', label }),
      removeLabel: (label) => setRemoving({ kind: 'label', label }),
      newCollection: () => setNaming({ kind: 'collection' }),
      renameCollection: (collection) => setNaming({ kind: 'collection', collection }),
      removeCollection: (collection) => setRemoving({ kind: 'collection', collection }),
    }),
    [],
  );
  // A name another one has is said in words; anything else as it came.
  const failed = (e: unknown) => notify(e instanceof Error && e.message === 'taken' ? strings.organise.taken : strings.playlists.failed(String(e)), 'error');

  const name = (typed: string) => {
    if (!naming) return;
    const work =
      naming.kind === 'label'
        ? naming.label === undefined ? createLabel(typed) : renameLabel(naming.label, typed)
        : naming.collection === undefined ? createCollection(typed) : updateCollection(naming.collection.id, { name: typed });
    void Promise.resolve(work).then(() => setNaming(null), failed);
  };
  const namingTitle = !naming
    ? ''
    : naming.kind === 'label'
      ? naming.label === undefined ? strings.organise.newLabel : strings.organise.renameLabel
      : naming.collection === undefined ? strings.organise.newCollection : strings.organise.renameCollection;
  const renaming = naming?.kind === 'label' ? naming.label !== undefined : naming?.collection !== undefined;

  return (
    <Ctx.Provider value={dialogs}>
      {children}
      <Modal
        isOpen={picking !== null}
        title={picking ? (picking.of === 'labels' ? strings.organise.labelsFor : strings.organise.collectionsFor)(what(picking.titles)) : ''}
        onClose={() => setPicking(null)}
        dismissible
      >
        {picking?.of === 'labels' ? <LabelsPicker titles={picking.titles} onClose={() => setPicking(null)} /> : undefined}
        {picking?.of === 'collections' ? <CollectionsPicker titles={picking.titles} onClose={() => setPicking(null)} /> : undefined}
      </Modal>
      <Modal isOpen={naming !== null} title={namingTitle} onClose={() => setNaming(null)}>
        {naming ? (
          <NameForm
            start={naming.kind === 'label' ? naming.label : naming.collection?.name}
            example={naming.kind === 'label' ? strings.organise.labelExample : strings.organise.collectionExample}
            action={renaming ? strings.playlists.save : strings.playlists.create}
            onSubmit={name}
            onCancel={() => setNaming(null)}
          />
        ) : undefined}
      </Modal>
      <Modal isOpen={removing !== null} title={removing?.kind === 'label' ? strings.organise.deleteLabel : strings.organise.deleteCollection} onClose={() => setRemoving(null)} dismissible>
        {removing ? (
          <ConfirmModal
            message={removing.kind === 'label' ? strings.organise.deleteLabelMessage(removing.label) : strings.organise.deleteCollectionMessage(removing.collection.name)}
            onConfirm={() => void (removing.kind === 'label' ? deleteLabel(removing.label) : deleteCollection(removing.collection.id)).catch(failed)}
            onClose={() => setRemoving(null)}
          />
        ) : undefined}
      </Modal>
    </Ctx.Provider>
  );
}

/** A title's own labels and collections, under its header: each opens its page. Nothing when it has none. */
export function OrganisedChips({ title, onLabel, onCollection }: { title: OrgTitle; onLabel?: (name: string) => void; onCollection?: (id: number) => void }) {
  const org = useOrganise();
  const [labels, collections] = [labelsOf(org, title), collectionsOf(org, title)];
  if (labels.length + collections.length === 0) return null;
  return (
    <div className="mp-organised">
      {labels.length > 0 ? (
        <div className="mp-organised-group" role="group" aria-label={strings.organise.labels}>
          <IconTag size={16} aria-hidden="true" />
          {labels.map((l) => (onLabel ? <TextButton key={l} onClick={() => onLabel(l)}>{l}</TextButton> : <Chip key={l}>{l}</Chip>))}
        </div>
      ) : undefined}
      {collections.length > 0 ? (
        <div className="mp-organised-group" role="group" aria-label={strings.organise.collections}>
          <IconLayers size={16} aria-hidden="true" />
          {collections.map((c) => (onCollection ? <TextButton key={c.id} onClick={() => onCollection(c.id)}>{c.name}</TextButton> : <Chip key={c.id}>{c.name}</Chip>))}
        </div>
      ) : undefined}
    </div>
  );
}
