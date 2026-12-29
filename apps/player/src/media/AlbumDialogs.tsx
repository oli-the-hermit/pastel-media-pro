import { useEffect, useState } from 'react';
import { IconLayers, EmptyState, FactList, Field, FormActions, FormHint, IconMusic, Modal, ModalForm, Select } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { FindDialog } from './FindDialog';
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
  return (
    <FindDialog<AlbumCandidate>
      about={target?.key ?? null}
      start={[target?.title ?? '', target?.artist ?? '']}
      fields={[{ label: words.albumLabel }, { label: words.artistLabel, placeholder: words.artistHint, className: 'mp-match-artist' }]}
      words={words}
      icon={<IconMusic size={18} />}
      row={(c) => ({ title: [c.title, c.year ? `(${c.year})` : ''].filter(Boolean).join(' '), description: about(c) })}
      search={([title, artist]) => searchAlbums(title, artist)}
      choose={(group) => setAlbumMatch(target?.key ?? '', group)}
      onClose={onClose}
    />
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
