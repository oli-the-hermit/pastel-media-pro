import { useState, type FormEvent } from 'react';
import { Button, FormActions, FormHint, FormRow, Modal, ModalForm } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { musicEditGet, musicEditSave, type MusicEditWhat } from './corrections';
import { EditFieldRow, isYear, useEditFields } from './EditFields';
import { Problem } from './Problem';
import { Failed, Reading } from './States';

/** What is edited in Music, with what it is called (shown under the dialog's name). */
export interface MusicEditTarget extends MusicEditWhat {
  name: string;
  /** An album with no artist of its own. */
  various?: boolean;
}

/** The fields in the order they are shown; the ones in a list of their own stand side by side. */
const FIELDS: Record<MusicEditTarget['kind'], (string | string[])[]> = {
  album: ['title', 'artist', ['year', 'disc'], 'genre', 'label'],
  song: ['title', 'artist', 'album', 'album_artist', ['number', 'disc', 'year']],
  artist: ['name'],
};
/** How many digits a number has. */
const DIGITS: Record<string, number> = { year: 4, number: 3, disc: 2 };
/** Left empty, these are the automatic value again. An album may have no genre, and a song no album. */
const NEVER_EMPTY = new Set(['title', 'artist', 'album_artist', 'name', 'year', 'number', 'disc']);
const isNumber = (text: string) => /^0*[1-9]\d*$/.test(text.trim());

function MusicEditForm({ target, onClose, onSaved }: { target: MusicEditTarget; onClose: () => void; onSaved?: (words: Record<string, string>) => void }) {
  const notify = useNotify();
  const [busy, setBusy] = useState(false);
  // A save that failed, said above the buttons until the next try.
  const [problem, setProblem] = useState('');
  const { kind, key } = target;
  const w = strings.music.edit;
  const edits = useEditFields(`${kind}:${key}`, () => musicEditGet({ kind, key }), NEVER_EMPTY);
  const { state, known, held, changes } = edits;
  if (state === null) return <Reading size="sm">{strings.edit.reading}</Reading>;
  if (!known) return <Failed size="sm" onRetry={edits.again}>{w.failed}</Failed>;

  const wrong = (name: string): string | undefined => {
    const now = held[name];
    if (!now?.own || !DIGITS[name]) return undefined;
    if (name === 'year') return isYear(now.value) ? undefined : strings.edit.yearError;
    return isNumber(now.value) ? undefined : w.numberError;
  };
  const bad = Object.keys(known.fields).some((name) => wrong(name));
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (busy || bad || changes.length === 0) return;
    setBusy(true);
    setProblem('');
    void musicEditSave({ kind, key }, changes)
      .then(
        () => {
          notify(strings.edit.saved, 'success');
          onSaved?.(Object.fromEntries(Object.entries(held).map(([name, h]) => [name, h.value.trim()])));
          onClose();
        },
        (x) => setProblem(strings.match.failed(String(x))),
      )
      .finally(() => setBusy(false));
  };
  const field = (name: string) => (
    <EditFieldRow
      key={name}
      edits={edits}
      name={name}
      label={w.fields[name] ?? name}
      digits={DIGITS[name]}
      placeholder={target.various && (name === 'artist' || name === 'album_artist') ? strings.music.variousArtists : undefined}
      error={wrong(name)}
      busy={busy}
    />
  );
  return (
    <ModalForm onSubmit={submit}>
      {FIELDS[kind].map((f) => (typeof f === 'string' ? field(f) : <FormRow key={f.join()}>{f.filter((name) => known.fields[name]).map(field)}</FormRow>))}
      <FormHint>{w.hints[kind]}</FormHint>
      <Problem>{problem}</Problem>
      <FormActions
        dirty={changes.length > 0}
        onCancel={onClose}
        primaryLabel={strings.edit.save}
        primaryDisabled={busy || bad || changes.length === 0}
        leading={
          edits.anyOwn ? (
            <Button disabled={busy} onClick={edits.resetAll}>
              {strings.edit.allAutomatic}
            </Button>
          ) : undefined
        }
      />
    </ModalForm>
  );
}

/**
 * Edit details of an album, a song or an artist (ux.md §6, revision 2026-12-23): what they are called and where they
 * belong, as the person wants it shown. A field they change is theirs from then on, and "Use automatic" lets go of
 * it. The files are never changed.
 */
export function MusicEditDialog({ target, onClose, onSaved }: {
  target: MusicEditTarget | null;
  onClose: () => void;
  /** Told what every field says now, once it was saved. */
  onSaved?: (words: Record<string, string>) => void;
}) {
  return (
    <Modal isOpen={target !== null} title={strings.edit.title} description={target?.name} onClose={onClose} wide>
      {target ? <MusicEditForm key={`${target.kind}:${target.key}`} target={target} onClose={onClose} onSaved={onSaved} /> : undefined}
    </Modal>
  );
}
