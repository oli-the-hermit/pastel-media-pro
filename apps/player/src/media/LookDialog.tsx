import { useCallback, useEffect, useState } from 'react';
import { ActionRow, Button, Chip, EmptyState, Modal, ModalForm } from '@pastel-studio/react';
import { strings } from '../strings';
import { AlbumMatchDialog, type AlbumTarget } from './AlbumDialogs';
import { useCover, usePoster } from './library';
import { MatchDialog, type MatchTarget } from './MatchDialog';
import { albumLookList, albumLookOk, lookupFailure, reasonsOf, searchOf, type AlbumLook } from './musicLookup';
import { lookList, lookOk, type Look } from './online';
import { Problem } from './Problem';

/** A file's name without its ending, as something to search for. */
const searchable = (name: string) => name.replace(/\.[a-z0-9]{2,4}$/i, '').replace(/[._]+/g, ' ');

const reasonOf = (reason: string) => (strings.look.reasons as Record<string, string>)[reason] ?? '';

/** One thing to look at: its picture, what it was taken for, what it is here, why it is not sure, and the two answers. */
function Row({ picture, square, found, name, reasons, busy, onOk, onFind }: {
  picture: string | undefined;
  /** An album's cover; a poster otherwise. */
  square?: boolean;
  found: string | null;
  name: string;
  reasons: string[];
  busy: boolean;
  onOk: () => void;
  onFind: () => void;
}) {
  return (
    <div role="listitem" className="mp-look-row">
      <span className={square ? 'mp-look-poster mp-look-poster--cover' : 'mp-look-poster'}>{picture ? <img src={picture} alt="" /> : undefined}</span>
      <div className="mp-look-text">
        <strong>{found ?? strings.look.nothing}</strong>
        <span className="mp-look-file">{name}</span>
        {reasons.length > 0 ? (
          <span className="mp-look-reasons">
            {reasons.map((r) => (
              <Chip key={r} tone="accent">{r}</Chip>
            ))}
          </span>
        ) : undefined}
      </div>
      <div className="mp-look-actions">
        <Button size="sm" disabled={busy} onClick={onOk}>
          {found ? strings.look.right : strings.look.leave}
        </Button>
        <Button size="sm" variant="tonal" disabled={busy} onClick={onFind}>
          {strings.look.find}
        </Button>
      </div>
    </div>
  );
}

function TitleRow({ look, ...rest }: { look: Look; busy: boolean; onOk: () => void; onFind: () => void }) {
  const poster = usePoster(look.poster);
  const found = look.found ? [look.found, look.year ? `(${look.year})` : ''].filter(Boolean).join(' ') : null;
  return <Row picture={poster} found={found} name={look.name} reasons={look.reasons.map(reasonOf).filter(Boolean)} {...rest} />;
}

function AlbumRow({ look, ...rest }: { look: AlbumLook; busy: boolean; onOk: () => void; onFind: () => void }) {
  const cover = useCover(look.albumId);
  const found = look.found ? [strings.album.foundAs(look.found, look.foundArtist), look.year ? `(${look.year})` : ''].filter(Boolean).join(' ') : null;
  const here = [look.name, look.artist].filter(Boolean).join(' · ');
  return <Row picture={cover} square found={found} name={here} reasons={reasonsOf(look.reasons)} {...rest} />;
}

/**
 * "Needs a look": unsure matches and what nothing was found for, each to confirm or to find, one after the other.
 * Films and series, or albums (`kind`): each has its own list, opened from its own part of Settings → Online.
 */
export function LookDialog({ open, kind = 'titles', onClose }: { open: boolean; kind?: 'titles' | 'albums'; onClose: () => void }) {
  const [titles, setTitles] = useState<Look[] | null>(null);
  const [albums, setAlbums] = useState<AlbumLook[] | null>(null);
  const [busy, setBusy] = useState(false);
  // An answer that could not be kept, said above Done until the next try.
  const [problem, setProblem] = useState('');
  const [finding, setFinding] = useState<MatchTarget | null>(null);
  const [findingAlbum, setFindingAlbum] = useState<AlbumTarget | null>(null);
  const read = useCallback(
    () => (kind === 'albums' ? albumLookList().then(setAlbums, () => setAlbums([])) : lookList().then(setTitles, () => setTitles([]))),
    [kind],
  );
  useEffect(() => {
    if (open) void read();
    else {
      setTitles(null);
      setAlbums(null);
      setProblem('');
    }
  }, [open, read]);
  const ok = (look: Look) => {
    setBusy(true);
    setProblem('');
    void lookOk(look.kind, look.key)
      .then(() => setTitles((all) => all?.filter((x) => x.kind !== look.kind || x.key !== look.key) ?? null), (e) => setProblem(strings.match.failed(String(e))))
      .finally(() => setBusy(false));
  };
  const okAlbum = (look: AlbumLook) => {
    setBusy(true);
    setProblem('');
    void albumLookOk(look.key)
      .then(() => setAlbums((all) => all?.filter((x) => x.key !== look.key) ?? null), (e) => setProblem(lookupFailure(e)))
      .finally(() => setBusy(false));
  };
  const items = kind === 'albums' ? albums : titles;
  return (
    <>
      <Modal isOpen={open && !finding && !findingAlbum} title={strings.look.title} description={kind === 'albums' ? strings.album.look.about : strings.look.about} onClose={onClose} dismissible wide>
        <ModalForm as="div">
          {items === null ? (
            <EmptyState size="sm">{strings.look.reading}</EmptyState>
          ) : items.length === 0 ? (
            <EmptyState size="sm">{strings.look.done}</EmptyState>
          ) : (
            <div role="list" className="mp-look-list" aria-label={strings.look.title}>
              {kind === 'albums'
                ? (albums ?? []).map((l) => (
                    <AlbumRow
                      key={l.key}
                      look={l}
                      busy={busy}
                      onOk={() => okAlbum(l)}
                      onFind={() => setFindingAlbum({ key: l.key, ...searchOf(l.name, l.artist) })}
                    />
                  ))
                : (titles ?? []).map((l) => (
                    <TitleRow
                      key={`${l.kind}:${l.key}`}
                      look={l}
                      busy={busy}
                      onOk={() => ok(l)}
                      onFind={() => setFinding({ kind: l.kind, key: l.key, name: l.found ?? searchable(l.name), year: l.found ? l.year : null })}
                    />
                  ))}
            </div>
          )}
          <Problem>{problem}</Problem>
          <ActionRow>
            <Button variant="primary" onClick={onClose}>
              {strings.organise.done}
            </Button>
          </ActionRow>
        </ModalForm>
      </Modal>
      <MatchDialog
        target={finding}
        onClose={() => {
          setFinding(null);
          void read();
        }}
      />
      <AlbumMatchDialog
        target={findingAlbum}
        onClose={() => {
          setFindingAlbum(null);
          void read();
        }}
      />
    </>
  );
}
