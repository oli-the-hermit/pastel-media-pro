import { useEffect, useMemo, useState } from 'react';
import { Field, FieldLock, TextArea, TextInput } from '@pastel-studio/react';
import { strings } from '../strings';
import type { EditChange, EditState } from './corrections';

/** A field as the form holds it. It is the person's own once it says something else than the automatic value. */
export interface Held {
  value: string;
  own: boolean;
}

const HINT_MAX = 160;
export const LOCK_WORDS = { editedByYou: strings.edit.own, useAutomatic: strings.edit.useAutomatic };
export const isYear = (text: string) => /^(18[7-9]\d|19\d\d|20\d\d|2100)$/.test(text.trim());
/** What the automatic value is, said under a field that holds the person's own. */
export const automaticHint = (text: string) =>
  text ? strings.edit.automatic(text.length > HINT_MAX ? `${text.slice(0, HINT_MAX).trimEnd()}…` : text) : strings.edit.automaticNone;

/**
 * The fields of Edit details, in Streaming and in Music: read once for what `id` names, held while they are typed in,
 * and the changes to save. `neverEmpty`: the fields that are the automatic value again when they are left empty.
 * `onRead` is told what was read, for what a form holds beside its fields.
 */
export function useEditFields(id: string, read: () => Promise<EditState>, neverEmpty: ReadonlySet<string>, onRead?: (state: EditState) => void) {
  const [state, setState] = useState<EditState | 'failed' | null>(null);
  /** Counts the Try agains: each reads once more. */
  const [tries, setTries] = useState(0);
  const [held, setHeld] = useState<Record<string, Held>>({});
  useEffect(() => {
    let alive = true;
    void read().then(
      (s) => {
        if (!alive) return;
        setState(s);
        setHeld(Object.fromEntries(Object.entries(s.fields).map(([name, f]) => [name, { value: f.value, own: f.own }])));
        onRead?.(s);
      },
      () => alive && setState('failed'),
    );
    return () => {
      alive = false;
    };
    // Only when something else is edited, or on Try again: both functions are made anew at every drawing
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, tries]);
  const known = state !== null && state !== 'failed' ? state : null;
  // Only what changed is sent: every other field stays as it is, the person's own or not.
  const changes = useMemo((): EditChange[] => {
    const out: EditChange[] = [];
    for (const [field, was] of Object.entries(known?.fields ?? {})) {
      const now = held[field];
      if (now && (now.own !== was.own || (now.own && now.value !== was.value))) out.push({ field, value: now.own ? now.value : null });
    }
    return out;
  }, [known, held]);
  const automatic = (field: string) => known?.fields[field]?.automatic ?? '';
  return {
    state,
    known,
    held,
    changes,
    anyOwn: Object.values(held).some((h) => h.own),
    again: () => {
      setState(null);
      setTries((n) => n + 1);
    },
    type: (field: string, text: string) => setHeld((h) => ({ ...h, [field]: { value: text, own: text !== automatic(field) && !(neverEmpty.has(field) && !text.trim()) } })),
    reset: (field: string) => setHeld((h) => ({ ...h, [field]: { value: automatic(field), own: false } })),
    resetAll: () => setHeld(Object.fromEntries(Object.entries(known?.fields ?? {}).map(([name, f]) => [name, { value: f.automatic, own: false }]))),
  };
}

/** One field of Edit details, with its lock: "Edited by you" and "Use automatic" once it holds the person's own words. */
export function EditFieldRow({ edits, name, label, long = false, digits = 0, placeholder, error, busy }: {
  edits: ReturnType<typeof useEditFields>;
  name: string;
  label: string;
  /** Several lines of text. */
  long?: boolean;
  /** A number of this many digits. */
  digits?: number;
  /** Shown while the field is empty, where the automatic value says nothing. */
  placeholder?: string;
  error?: string;
  busy: boolean;
}) {
  const was = edits.known?.fields[name];
  const now = edits.held[name];
  if (!was || !now) return null;
  const change = (e: { target: { value: string } }) => edits.type(name, e.target.value);
  return (
    <Field
      label={label}
      hint={now.own ? automaticHint(was.automatic || (placeholder ?? '')) : undefined}
      error={error}
      action={<FieldLock own={now.own} onReset={() => edits.reset(name)} disabled={busy} labels={LOCK_WORDS} />}
    >
      {long ? (
        <TextArea value={now.value} onChange={change} placeholder={was.automatic || placeholder} rows={5} maxLength={4000} />
      ) : (
        <TextInput value={now.value} onChange={change} placeholder={was.automatic || placeholder} maxLength={digits || 300} inputMode={digits ? 'numeric' : undefined} />
      )}
    </Field>
  );
}
