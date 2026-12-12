import { useEffect, useRef, useState, type FormEvent } from 'react';
import { IconSearch, IconLayers, ActionRow, Button, EmptyState, FactList, Field, FormActions, FormHint, IconMusic, ListRow, Modal, ModalForm, Select, TextInput } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { Failed, Reading } from './States';
import type { LibTrack } from './library';
import { albumEditions, creditLines, editionLine, kindOf, lookupFailure, searchAlbums, setAlbumEdition, setAlbumMatch, type AlbumCandidate, type Edition, type Listed } from './musicLookup';
import { Problem } from './Problem';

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
  // A pick that could not be kept, said above the buttons until the next try.
  const [trouble, setTrouble] = useState('');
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
    setTrouble('');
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
    setTrouble('');
    void setAlbumMatch(target.key, group)
      .then(
        () => {
          notify(group == null ? words.removed : words.saved, 'success');
          onClose();
        },
        (e) => setTrouble(lookupFailure(e)),
      )
      .finally(() => setBusy(false));
  };

  return (
    <Modal isOpen={target !== null} title={words.title} onClose={onClose} dismissible wide>
      {target ? (
        <ModalForm as="div">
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
          <Problem>{trouble}</Problem>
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
        <ModalForm as="div">
          <FactList facts={creditLines(target.listed).map(([label, value]) => ({ label, value }))} />
          <FormHint>{w.from}</FormHint>
        </ModalForm>
      ) : undefined}
    </Modal>
  );
}

/** What "Files…" is asked about: a song that is in the library more than once, the copy that plays first. */
export interface SongFilesTarget {
  title: string;
  files: LibTrack[];
}

/** A file in a line: its format, then that it keeps every bit or else its bitrate (which says nothing of a lossless file). */
function quality(file: LibTrack): string {
  const w = strings.album.files;
  const format = /\.([a-z0-9]+)$/i.exec(file.path)?.[1].toUpperCase() ?? '';
  return [format, file.lossless ? w.lossless : file.kbps ? w.kbps(file.kbps) : '', file.missing ? w.missing : ''].filter(Boolean).join(' · ');
}

/** A path as people know it: without the prefix Windows puts before a long one. */
const shownPath = (path: string) => path.replace(/^\\\\\?\\/, '');

/** "Files…": every copy the library holds of a song, the one that plays first (ux.md §6). Nothing is changed here. */
export function SongFilesDialog({ target, onClose }: { target: SongFilesTarget | null; onClose: () => void }) {
  const w = strings.album.files;
  return (
    <Modal isOpen={target !== null} title={target ? w.title(target.title) : ''} onClose={onClose} dismissible wide>
      {target ? (
        <ModalForm as="div">
          <FactList facts={target.files.map((file, i) => ({ label: i === 0 ? w.plays : w.copy(i + 1), value: [quality(file), shownPath(file.path)] }))} />
          <FormHint>{w.hint}</FormHint>
        </ModalForm>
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
  // A save that failed, said above the buttons until the next try.
  const [trouble, setTrouble] = useState('');
  const opened = target?.key ?? '';
  const was = target?.own ? (target.edition ?? BEST) : BEST;
  useEffect(() => {
    if (!target) return;
    let alive = true;
    setEditions(null);
    setProblem('');
    setTrouble('');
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
    setTrouble('');
    void setAlbumEdition(target.key, picked === BEST ? null : picked)
      .then(
        () => {
          notify(picked === BEST ? w.savedBest : w.saved, 'success');
          onClose();
        },
        (e) => setTrouble(lookupFailure(e)),
      )
      .finally(() => setBusy(false));
  };
  const inUse = !target?.own && editions?.find((e) => e.id === target?.edition);

  return (
    // A form: Escape does not close it (ux.md §6, the dialogs).
    <Modal isOpen={target !== null} title={w.title} description={w.about} onClose={onClose}>
      {target ? (
        <ModalForm as="div">
          {problem ? (
            <Failed size="sm">{problem}</Failed>
          ) : editions === null ? (
            <Reading size="sm">{w.reading}</Reading>
          ) : editions.length === 0 ? (
            <EmptyState size="sm" icon={<IconLayers />} title={w.nothing} />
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
          <Problem>{trouble}</Problem>
          <FormActions dirty={picked !== was} onCancel={onClose} primaryLabel={w.save} primaryDisabled={busy || !editions || editions.length === 0 || picked === was} onPrimary={save} />
        </ModalForm>
      ) : undefined}
    </Modal>
  );
}
