import { useEffect, useRef, useState, type FormEvent } from 'react';
import { ActionRow, Button, EmptyState, Field, FormHint, IconFileVideo, IconMonitor, IconSearch, ListRow, Modal, ModalForm, TextInput } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { Reading } from './States';
import { posterOf, searchTitles, setMatch, type Candidate, type Found, type TitleKind } from './online';
import { Problem } from './Problem';

/** What "Not the right title?" is asked about: a film (by its file's path) or a series (by its key). */
export interface MatchTarget {
  kind: TitleKind;
  key: string;
  /** A film's files, when there are several: they are one title. */
  keys?: string[];
  /** What the library calls it now: the first thing searched for. */
  name: string;
  year?: number | null;
}

/** What was searched for: the pages that follow ask for the same. */
interface Asked {
  query: string;
  year: number | null;
}

const yearOf = (text: string): number | null => (/^(18|19|20)\d{2}$/.test(text.trim()) ? Number(text.trim()) : null);

/** A result: its poster (the kind of title while there is none), its name and year, and a few words. */
function Result({ candidate: c, kind, disabled, onClick }: { candidate: Candidate; kind: TitleKind; disabled: boolean; onClick: () => void }) {
  const [poster, setPoster] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    void posterOf(c.posterPath).then((p) => alive && setPoster(p ?? null));
    return () => {
      alive = false;
    };
  }, [c.posterPath]);
  return (
    <ListRow
      icon={kind === 'movie' ? <IconFileVideo size={18} /> : <IconMonitor size={18} />}
      picture={poster}
      title={[c.title, c.year ? `(${c.year})` : ''].filter(Boolean).join(' ')}
      description={[c.originalTitle && c.originalTitle !== c.title ? c.originalTitle : '', c.overview].filter(Boolean).join(' · ') || undefined}
      disabled={disabled}
      onClick={onClick}
    />
  );
}

/**
 * "Not the right title?": search TMDB for what the person types (a name, with its year or without, or an IMDb or
 * TMDB address) and pick the title this really is, or say it has no match. Their answer is kept: no later lookup
 * undoes it.
 */
export function MatchDialog({ target, onClose }: { target: MatchTarget | null; onClose: () => void }) {
  const notify = useNotify();
  const [query, setQuery] = useState('');
  const [year, setYear] = useState('');
  const [found, setFound] = useState<Found | null>(null);
  const [busy, setBusy] = useState(false);
  // A search or a pick that failed, said above the buttons until the next try.
  const [problem, setProblem] = useState('');
  const asked = useRef<Asked>({ query: '', year: null });
  /** Counts the searches: an answer that comes after a newer search was started is let go. */
  const turn = useRef(0);
  const failed = (e: unknown) => setProblem(strings.match.failed(String(e)));

  const search = (next: Asked, page = 1) => {
    if (!target || !next.query.trim()) return;
    asked.current = next;
    const mine = ++turn.current;
    setBusy(true);
    setProblem('');
    void searchTitles(target.kind, next.query, next.year, page)
      .then((answer) => {
        if (mine !== turn.current) return;
        setFound((before) => {
          if (page === 1 || !before) return answer;
          const known = new Set(before.results.map((c) => c.id));
          return { ...answer, anyYear: before.anyYear, results: [...before.results, ...answer.results.filter((c) => !known.has(c.id))] };
        });
      }, failed)
      .finally(() => mine === turn.current && setBusy(false));
  };
  // Opened: what the library calls it is searched for at once.
  const opened = target ? `${target.kind}:${target.key}` : '';
  useEffect(() => {
    if (!target) return;
    setQuery(target.name);
    setYear(target.year ? String(target.year) : '');
    setFound(null);
    search({ query: target.name, year: target.year ?? null });
    // Only when another title is asked about
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [opened]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    search({ query, year: yearOf(year) });
  };
  const choose = (id: number | null) => {
    if (!target) return;
    setBusy(true);
    setProblem('');
    const all = async () => {
      for (const key of target.keys ?? [target.key]) await setMatch(target.kind, key, id);
    };
    void all()
      .then(() => {
        notify(id == null ? strings.match.removed : strings.match.saved, 'success');
        onClose();
      }, failed)
      .finally(() => setBusy(false));
  };
  const nothing = found?.otherKind && target ? strings.match.otherKind(target.kind) : strings.match.nothing;

  return (
    <Modal isOpen={target !== null} title={strings.match.title} onClose={onClose} dismissible wide>
      {target ? (
        <ModalForm as="div">
          <form className="mp-match-search" onSubmit={submit}>
            <Field label={strings.match.searchLabel(target.kind)}>
              <TextInput value={query} onChange={(e) => setQuery(e.target.value)} maxLength={300} />
            </Field>
            <Field label={strings.match.yearLabel} className="mp-match-year">
              <TextInput value={year} onChange={(e) => setYear(e.target.value)} placeholder={strings.match.yearHint} inputMode="numeric" maxLength={4} />
            </Field>
            <Button type="submit" variant="primary" disabled={busy || !query.trim()}>
              {strings.match.search}
            </Button>
          </form>
          <FormHint>{strings.match.searchHint}</FormHint>
          {found === null ? (
            busy ? <Reading size="sm">{strings.match.searching}</Reading> : undefined
          ) : found.results.length === 0 ? (
            <EmptyState size="sm" icon={<IconSearch />} title={nothing} />
          ) : (
            <>
              <FormHint role="status">
                {[found.anyYear && asked.current.year ? strings.match.anyYear(asked.current.year) : '', strings.match.found(found.results.length, found.total)].filter(Boolean).join(' ')}
              </FormHint>
              <div className="mp-match-list">
                <div role="list" className="mp-match-results" aria-label={strings.match.results}>
                  {found.results.map((c) => (
                    <div role="listitem" key={c.id}>
                      <Result candidate={c} kind={target.kind} disabled={busy} onClick={() => choose(c.id)} />
                    </div>
                  ))}
                </div>
                {found.page < found.pages ? (
                  <div className="mp-match-more">
                    <Button disabled={busy} onClick={() => search(asked.current, found.page + 1)}>
                      {strings.match.more}
                    </Button>
                  </div>
                ) : undefined}
              </div>
            </>
          )}
          <Problem>{problem}</Problem>
          <ActionRow>
            <Button disabled={busy} onClick={() => choose(null)}>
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
