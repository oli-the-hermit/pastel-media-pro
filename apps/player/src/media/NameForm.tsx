import { useState, type FormEvent } from 'react';
import { Field, FormActions, FormError, ModalForm, TextArea, TextInput } from '@pastel-studio/react';
import { strings } from '../strings';

/**
 * The one form that gives or changes a name: a playlist's or a watchlist's (with a few words about it), a label's,
 * a collection's. It waits for its save: the caller closes the dialog when that worked, and when it did not the
 * form says why, above its buttons, and stays. Cancel shows once something was typed.
 */
export function NameForm({ name: start = '', description: about, example, maxLength = 120, action, failure, onSubmit, onCancel }: {
  /** The name it opens with: the one being changed. */
  name?: string;
  /** Given (even empty), the form also asks for a few words about it. */
  description?: string;
  /** Shown in the empty name field. */
  example?: string;
  maxLength?: number;
  /** The main button's word: "Create", "Save". */
  action: string;
  /** What to say of a save that failed; "That could not be changed: …" by default. */
  failure?: (error: unknown) => string;
  /** Saves, and closes the dialog once it worked. A rejection is said in the form. */
  onSubmit: (name: string, description: string) => Promise<unknown>;
  onCancel: () => void;
}) {
  const [name, setName] = useState(start);
  const [description, setDescription] = useState(about ?? '');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState('');
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!name.trim() || busy) return;
    setBusy(true);
    setProblem('');
    void onSubmit(name, description)
      .catch((x: unknown) => setProblem(failure ? failure(x) : strings.playlists.failed(String(x))))
      .finally(() => setBusy(false));
  };
  return (
    <ModalForm onSubmit={submit}>
      <Field label={strings.playlists.name}>
        <TextInput value={name} onChange={(e) => setName(e.target.value)} placeholder={example} maxLength={maxLength} required />
      </Field>
      {about === undefined ? undefined : (
        <Field label={strings.playlists.description} labelHint={strings.playlists.optional}>
          <TextArea value={description} onChange={(e) => setDescription(e.target.value)} rows={3} maxLength={500} />
        </Field>
      )}
      {problem ? <FormError>{problem}</FormError> : undefined}
      <FormActions dirty={name !== start || description !== (about ?? '')} onCancel={onCancel} primaryLabel={action} primaryDisabled={busy || !name.trim()} />
    </ModalForm>
  );
}
