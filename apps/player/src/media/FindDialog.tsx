import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { ActionRow, Button, EmptyState, Field, FormHint, IconSearch, ListRow, Modal, ModalForm, TextInput } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { lookupFailure } from './musicLookup';
import { Problem } from './Problem';
import { Failed, Reading } from './States';

/**
 * "Find it…" at MusicBrainz, for an album or an artist: what the library calls it is searched for at once, and the
 * person picks what it really is, or says it has no match. The answer is kept: no later lookup undoes it. The files
 * are never changed.
 */
export function FindDialog<C extends { id: string }>({ about, start, fields, words, icon, row, search, choose, onClose }: {
  /** What is asked about, by a key of its own; nothing closes the dialog. */
  about: string | null;
  /** What the fields say at first, one for each of `fields`; without a word in the first nothing is searched. */
  start: string[];
  fields: { label: string; placeholder?: string; className?: string }[];
  words: { title: string; hint: string; nothing: string; found: (n: number) => string; results: string; saved: string; removed: string };
  icon: ReactNode;
  row: (found: C) => { title: string; description?: string };
  search: (typed: string[]) => Promise<C[]>;
  choose: (id: string | null) => Promise<unknown>;
  onClose: () => void;
}) {
  const notify = useNotify();
  const [typed, setTyped] = useState<string[]>([]);
  const [found, setFound] = useState<C[] | null>(null);
  const [problem, setProblem] = useState('');
  // A pick that could not be kept, said above the buttons until the next try.
  const [trouble, setTrouble] = useState('');
  const [busy, setBusy] = useState(false);
  /** Counts the searches: an answer that comes after a newer search was started is let go. */
  const turn = useRef(0);

  const look = (what: string[]) => {
    if (about === null || !what[0]?.trim()) return;
    const mine = ++turn.current;
    setBusy(true);
    setProblem('');
    void search(what)
      .then(
        (answer) => mine === turn.current && setFound(answer),
        (e) => {
          if (mine !== turn.current) return;
          setFound(null);
          setProblem(lookupFailure(e));
        },
      )
      .finally(() => mine === turn.current && setBusy(false));
  };
  useEffect(() => {
    if (about === null) return;
    setTyped(start);
    setFound(null);
    setTrouble('');
    look(start);
    // Only when something else is asked about
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [about]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    look(typed);
  };
  const pick = (id: string | null) => {
    setBusy(true);
    setTrouble('');
    void choose(id)
      .then(
        () => {
          notify(id === null ? words.removed : words.saved, 'success');
          onClose();
        },
        (e) => setTrouble(lookupFailure(e)),
      )
      .finally(() => setBusy(false));
  };

  return (
    <Modal isOpen={about !== null} title={words.title} onClose={onClose} dismissible wide>
      {about !== null ? (
        <ModalForm as="div">
          <form className="mp-match-search" onSubmit={submit}>
            {fields.map((f, i) => (
              <Field key={f.label} label={f.label} className={f.className}>
                <TextInput value={typed[i] ?? ''} onChange={(e) => setTyped(fields.map((_, at) => (at === i ? e.target.value : (typed[at] ?? ''))))} placeholder={f.placeholder} maxLength={300} />
              </Field>
            ))}
            <Button type="submit" variant="primary" disabled={busy || !typed[0]?.trim()}>
              {strings.match.search}
            </Button>
          </form>
          <FormHint>{words.hint}</FormHint>
          {problem ? (
            <Failed size="sm">{problem}</Failed>
          ) : found === null ? (
            busy ? <Reading size="sm">{strings.match.searching}</Reading> : undefined
          ) : found.length === 0 ? (
            <EmptyState size="sm" icon={<IconSearch />} title={words.nothing} />
          ) : (
            <>
              <FormHint role="status">{words.found(found.length)}</FormHint>
              <div className="mp-match-list">
                <div role="list" className="mp-rows" aria-label={words.results}>
                  {found.map((c) => (
                    <div role="listitem" key={c.id}>
                      <ListRow icon={icon} {...row(c)} disabled={busy} onClick={() => pick(c.id)} />
                    </div>
                  ))}
                </div>
              </div>
            </>
          )}
          <Problem>{trouble}</Problem>
          <ActionRow>
            <Button disabled={busy} onClick={() => pick(null)}>
              {strings.match.none}
            </Button>
            <Button disabled={busy} onClick={onClose}>
              {strings.match.cancel}
            </Button>
          </ActionRow>
        </ModalForm>
      ) : undefined}
    </Modal>
  );
}
