import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Button, EmptyState, Field, FormActions, IconMusic, ListRow, Modal, Select, TextInput } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { albumEditions, creditLines, editionLine, kindOf, lookupFailure, searchAlbums, setAlbumEdition, setAlbumMatch, type AlbumCandidate, type Edition, type Listed } from './musicLookup';

/** What "Not the right album?" is asked about: an album, by its key, and what the library calls it now. */
export interface AlbumTarget {
  key: string;
  title: string;
  /** Empty for an album by many. */
  artist: string;
}

const words = strings.album.match;

/** An answer in a line: who it is by, and what kind of album it is. */
const about = (c: AlbumCandidate) => [c.artist, kindOf(c)?.word ?? ''].filter(Boolean).join(' · ') || undefined;

/**
 * "Not the right album?": search MusicBrainz for the album's name (and its artist) and pick the album this really
 * is, or say it has no match. The answer is kept: no later lookup undoes it. The files are never changed.
 */
export function AlbumMatchDialog({ target, onClose }: { target: AlbumTarget | null; onClose: () => void }) {
  const notify = useNotify();
  const [title, setTitle] = useState('');
  const [artist, setArtist] = useState('');
  const [found, setFound] = useState<AlbumCandidate[] | null>(null);
  const [problem, setProblem] = useState('');
  const [busy, setBusy] = useState(false);
  /** Counts the searches: an answer that comes after a newer search was started is let go. */
  const turn = useRef(0);

  const search = (album: string, by: string) => {
    if (!target || !album.trim()) return;
    const mine = ++turn.current;
    setBusy(true);
    setProblem('');
    void searchAlbums(album, by)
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
  // Opened: what the library calls it is searched for at once.
  const opened = target?.key ?? '';
  useEffect(() => {
    if (!target) return;
    setTitle(target.title);
    setArtist(target.artist);
    setFound(null);
    search(target.title, target.artist);
    // Only when another album is asked about
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [opened]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    search(title, artist);
  };
  const choose = (group: string | null) => {
    if (!target) return;
    setBusy(true);
    void setAlbumMatch(target.key, group)
      .then(
        () => {
          notify(group == null ? words.removed : words.saved, 'success');
          onClose();
        },
        (e) => notify(lookupFailure(e), 'error'),
      )
      .finally(() => setBusy(false));
  };

  return (
    <Modal isOpen={target !== null} title={words.title} onClose={onClose} dismissible wide>
      {target ? (
        <div className="mp-form">
          <form className="mp-match-search" onSubmit={submit}>
            <Field label={words.albumLabel}>
              <TextInput value={title} onChange={(e) => setTitle(e.target.value)} maxLength={300} />
            </Field>
            <Field label={words.artistLabel} className="mp-match-artist">
              <TextInput value={artist} onChange={(e) => setArtist(e.target.value)} placeholder={words.artistHint} maxLength={300} />
            </Field>
            <Button type="submit" variant="primary" disabled={busy || !title.trim()}>
              {strings.match.search}
            </Button>
          </form>
          <p className="mp-match-count">{words.hint}</p>
          {problem ? (
            <EmptyState size="sm">{problem}</EmptyState>
          ) : found === null ? (
            <EmptyState size="sm">{busy ? strings.match.searching : ''}</EmptyState>
          ) : found.length === 0 ? (
            <EmptyState size="sm">{words.nothing}</EmptyState>
          ) : (
            <>
              <p className="mp-match-count" role="status">
                {words.found(found.length)}
              </p>
              <div className="mp-match-list">
                <div role="list" className="mp-match-results" aria-label={words.results}>
                  {found.map((c) => (
                    <div role="listitem" key={c.id}>
                      <ListRow
                        icon={<IconMusic size={18} />}
                        title={[c.title, c.year ? `(${c.year})` : ''].filter(Boolean).join(' ')}
                        description={about(c)}
                        disabled={busy}
                        onClick={() => choose(c.id)}
                      />
                    </div>
                  ))}
                </div>
              </div>
            </>
          )}
          <div className="mp-match-foot">
            <Button disabled={busy} onClick={() => choose(null)}>
              {strings.match.none}
            </Button>
            <Button disabled={busy} onClick={onClose}>
              {strings.match.cancel}
            </Button>
          </div>
        </div>
      ) : undefined}
    </Modal>
  );
}

/** What "Credits…" shows: a song's title, and what the edition's track list says of it. */
export interface CreditsTarget {
  title: string;
  listed: Listed;
}

/** "Credits…": who wrote a song, who produced it and who played on it, as MusicBrainz lists them. */
export function CreditsDialog({ target, onClose }: { target: CreditsTarget | null; onClose: () => void }) {
  const w = strings.album.credits;
  return (
    <Modal isOpen={target !== null} title={target ? w.title(target.title) : ''} onClose={onClose} dismissible>
      {target ? (
        <div className="mp-form">
          <dl className="mp-details">
            {creditLines(target.listed).map(([heading, names]) => (
              <div key={heading}>
                <dt>{heading}</dt>
                {names.map((n, i) => (
                  <dd key={i}>{n}</dd>
                ))}
              </div>
            ))}
          </dl>
          <div className="mp-match-foot">
            <span className="mp-match-count">{w.from}</span>
            <Button onClick={onClose}>{w.close}</Button>
          </div>
        </div>
      ) : undefined}
    </Modal>
  );
}

/** What "Which edition?" is asked about: an album, the edition its songs are taken for, and whether the person picked it. */
export interface EditionTarget {
  key: string;
  edition: string | null;
  own: boolean;
}

/** The choice the app makes by itself, in the list. */
const BEST = '';

/**
 * "Which edition?": the editions MusicBrainz lists of the album this one was taken for, to pick the one these
 * files are, or to give the choice back to the app.
 */
export function EditionDialog({ target, onClose }: { target: EditionTarget | null; onClose: () => void }) {
  const notify = useNotify();
  const w = strings.album.editions;
  const [editions, setEditions] = useState<Edition[] | null>(null);
  const [problem, setProblem] = useState('');
  const [picked, setPicked] = useState(BEST);
  const [busy, setBusy] = useState(false);
  const opened = target?.key ?? '';
  const was = target?.own ? (target.edition ?? BEST) : BEST;
  useEffect(() => {
    if (!target) return;
    let alive = true;
    setEditions(null);
    setProblem('');
    setPicked(was);
    void albumEditions(target.key).then(
      (all) => alive && setEditions(all),
      (e) => alive && setProblem(lookupFailure(e)),
    );
    return () => {
      alive = false;
    };
    // Only when another album is asked about
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [opened]);

  const save = () => {
    if (!target) return;
    setBusy(true);
    void setAlbumEdition(target.key, picked === BEST ? null : picked)
      .then(
        () => {
          notify(picked === BEST ? w.savedBest : w.saved, 'success');
          onClose();
        },
        (e) => notify(lookupFailure(e), 'error'),
      )
      .finally(() => setBusy(false));
  };
  const inUse = !target?.own && editions?.find((e) => e.id === target?.edition);

  return (
    <Modal isOpen={target !== null} title={w.title} onClose={onClose} dismissible>
      {target ? (
        <div className="mp-form">
          <p className="mp-match-count">{w.about}</p>
          {problem ? (
            <EmptyState size="sm">{problem}</EmptyState>
          ) : editions === null ? (
            <EmptyState size="sm">{w.reading}</EmptyState>
          ) : editions.length === 0 ? (
            <EmptyState size="sm">{w.nothing}</EmptyState>
          ) : (
            <Field label={w.label} hint={inUse ? w.inUse(editionLine(inUse)) : undefined} htmlFor="mp-album-edition">
              <Select
                id="mp-album-edition"
                value={picked}
                options={[{ value: BEST, label: w.best }, ...editions.map((e) => ({ value: e.id, label: editionLine(e) }))]}
                onChange={setPicked}
                disabled={busy}
              />
            </Field>
          )}
          <FormActions dirty={picked !== was} onCancel={onClose} primaryLabel={w.save} primaryDisabled={busy || !editions || editions.length === 0 || picked === was} onPrimary={save} />
        </div>
      ) : undefined}
    </Modal>
  );
}
