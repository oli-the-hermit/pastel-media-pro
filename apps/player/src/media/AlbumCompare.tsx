import { useEffect, useRef, useState, type ReactNode } from 'react';
import { ActionRow, Button, Chip, FormHint, Modal, ModalForm, TrackCompare, type TrackCompareRow, type TrackCompareSong } from '@pastel-studio/react';
import { strings } from '../strings';
import { useCover, usePoster } from './library';
import { albumLookOk, compareAlbum, foundCover, lookupFailure, reasonsOf, type Compared, type ComparedSide, type ComparedSong } from './musicLookup';
import { Problem } from './Problem';
import { Failed, Reading } from './States';
import { useLatest } from './steady';

/** An album here that was taken for one of MusicBrainz's. */
export interface CompareTarget {
  key: string;
  albumId: string;
}

const words = strings.album.compare;
/** A cover online is only asked for once the album has been looked at for a moment, not of each one passed by. */
const LOOKED_MS = 400;

const facts = (s: ComparedSide) => [s.year ? String(s.year) : '', s.songs > 0 ? strings.album.editions.songs(s.songs) : ''].filter(Boolean).join(' · ') || undefined;
const song = (s: ComparedSong | null): TrackCompareSong | undefined => (s ? { number: s.number ?? undefined, title: s.title, duration: s.secs ?? undefined } : undefined);
const rowsOf = (c: Compared): TrackCompareRow[] => c.rows.map((r, i) => ({ id: String(i), disc: r.disc, left: song(r.mine), right: song(r.theirs), differs: r.differs }));

/**
 * An album here beside the one it was taken for: the covers, then song by song, with "It is right" (Enter) and "Another
 * one…". Both "Needs a look" and an album's own page show it. `onStep`: ← and → go to the other albums that wait.
 */
export function AlbumCompare({ target, description, onRight, onOther, onStep, children }: {
  target: CompareTarget;
  /** Over the two: how many wait. */
  description?: string;
  /** It was confirmed, and kept. */
  onRight: () => void;
  /** "Another one…": the search. */
  onOther?: () => void;
  onStep?: (by: 1 | -1) => void;
  /** More buttons, before the main one. */
  children?: ReactNode;
}) {
  const { key, albumId } = target;
  // What was read, and of which album: what is shown never belongs to the one before.
  const [read, setRead] = useState<{ key: string; compared: Compared | 'failed' | null } | null>(null);
  const [online, setOnline] = useState<{ key: string; hash: string | null } | null>(null);
  const [problem, setProblem] = useState('');
  const [tries, setTries] = useState(0);
  const busy = useRef(false);
  const right = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    let alive = true;
    setProblem('');
    void compareAlbum(key).then((compared) => alive && setRead({ key, compared }), () => alive && setRead({ key, compared: 'failed' }));
    const timer = window.setTimeout(() => void foundCover(key).then((hash) => alive && setOnline({ key, hash }), () => {}), LOOKED_MS);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [key, tries]);
  const mine = useCover(albumId);
  const theirs = usePoster(online?.key === key ? online.hash : null);
  const compared = read?.key === key ? read.compared : undefined;
  const shown = compared && compared !== 'failed' ? compared : null;

  // Only what can be seen is answered: a key pressed twice never confirms the album that has just come up.
  const confirm = () => {
    if (busy.current || !shown) return;
    busy.current = true;
    setProblem('');
    void albumLookOk(key)
      .then(onRight, (e) => setProblem(lookupFailure(e)))
      .finally(() => {
        busy.current = false;
      });
  };
  const onKey = useLatest((e: KeyboardEvent) => {
    if (e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
    const at = e.target instanceof Element ? e.target : null;
    if (at?.closest('input, textarea, select, [role="menu"], [role="listbox"]')) return;
    const step = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0;
    if (step && onStep) onStep(step);
    else if (e.key === 'Enter' && e.repeat) {
      // Held down: not a second answer.
    } else if (e.key === 'Enter' && !at?.closest('button, a')) confirm();
    else return;
    // Not the dialog's own arrows, nor the player's.
    e.preventDefault();
    e.stopPropagation();
  });
  useEffect(() => {
    window.addEventListener('keydown', onKey, true);
    // The answer has the focus from the start, so Enter gives it.
    right.current?.focus();
    return () => window.removeEventListener('keydown', onKey, true);
  }, [onKey]);

  const why = shown ? reasonsOf(shown.reasons) : [];
  return (
    <>
      {description || why.length > 0 ? (
        <div className="mp-compare-why">
          {description ? <span role="status">{description}</span> : undefined}
          {why.map((r) => (
            <Chip key={r} tone="accent">{r}</Chip>
          ))}
        </div>
      ) : undefined}
      <div className="mp-compare" role="group" aria-label={words.title} tabIndex={0}>
        {compared === undefined ? (
          <Reading size="sm">{strings.look.reading}</Reading>
        ) : !shown ? (
          <Failed size="sm" onRetry={() => setTries((n) => n + 1)}>{words.failed}</Failed>
        ) : (
          <>
            <TrackCompare
              left={{ name: words.mine, title: shown.mine.title, artist: shown.mine.artist || undefined, facts: facts(shown.mine), cover: mine }}
              right={{ name: words.theirs, title: shown.found.title, artist: shown.found.artist, facts: facts(shown.found), cover: theirs }}
              rows={rowsOf(shown)}
              ariaLabel={words.songs}
            />
            {shown.rows.length === 0 ? <FormHint>{words.noSongs}</FormHint> : undefined}
          </>
        )}
      </div>
      <Problem>{problem}</Problem>
      <ActionRow>
        {children}
        {onOther ? <Button onClick={onOther}>{words.other}</Button> : undefined}
        <Button ref={right} variant="primary" onClick={confirm}>
          {strings.look.right}
        </Button>
      </ActionRow>
    </>
  );
}

/** "Compare…" on an album's own page: the album beside the one it was taken for. */
export function CompareDialog({ target, onRight, onOther, onClose }: { target: CompareTarget | null; onRight: () => void; onOther?: () => void; onClose: () => void }) {
  return (
    <Modal isOpen={target !== null} title={words.title} onClose={onClose} dismissible size="xl">
      {target ? (
        <ModalForm as="div">
          <AlbumCompare key={target.key} target={target} onRight={onRight} onOther={onOther} />
        </ModalForm>
      ) : undefined}
    </Modal>
  );
}
