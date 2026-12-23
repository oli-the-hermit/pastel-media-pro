import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ActionRow, Button, Chip, EmptyState, IconCheck, IconFileVideo, IconMusic, ListRow, Modal, ModalForm } from '@pastel-studio/react';
import { strings } from '../strings';
import { AlbumCompare } from './AlbumCompare';
import { AlbumMatchDialog, type AlbumTarget } from './AlbumDialogs';
import { ArtistLookDialog } from './ArtistDialogs';
import { useCover, usePoster } from './library';
import { MatchDialog, type MatchTarget } from './MatchDialog';
import { albumLookList, albumLookOk, lookupFailure, reasonsOf, searchOf, type AlbumLook } from './musicLookup';
import { lookList, lookOk, type Look } from './online';
import { Problem } from './Problem';
import { Reading } from './States';

/** A file's name without its ending, as something to search for. */
const searchable = (name: string) => name.replace(/\.[a-z0-9]{2,4}$/i, '').replace(/[._]+/g, ' ');

const reasonOf = (reason: string) => (strings.look.reasons as Record<string, string>)[reason] ?? '';

/** One thing to look at: its picture, what it was taken for, what it is here, why it is not sure, and the two answers. */
function Row({ picture, square, found, name, reasons, busy, onOk, onCompare, onFind }: {
  picture: string | undefined;
  /** An album's cover; a poster otherwise. */
  square?: boolean;
  found: string | null;
  name: string;
  reasons: string[];
  busy: boolean;
  onOk: () => void;
  /** An album that was taken for one: beside each other, in place of "It is right" unseen. */
  onCompare?: () => void;
  onFind: () => void;
}) {
  return (
    <ListRow
      as="div"
      role="listitem"
      icon={square ? <IconMusic size={18} /> : <IconFileVideo size={18} />}
      picture={picture ?? null}
      pictureShape={square ? 'square' : 'poster'}
      title={found ?? strings.look.nothing}
      description={name}
      actions={
        <>
          <Button size="sm" disabled={busy} onClick={onCompare ?? onOk}>
            {onCompare ? strings.album.compare.open : found ? strings.look.right : strings.look.leave}
          </Button>
          <Button size="sm" variant="tonal" disabled={busy} onClick={onFind}>
            {strings.look.find}
          </Button>
        </>
      }
    >
      {reasons.length > 0 ? reasons.map((r) => <Chip key={r} tone="accent">{r}</Chip>) : undefined}
    </ListRow>
  );
}

function TitleRow({ look, ...rest }: { look: Look; busy: boolean; onOk: () => void; onFind: () => void }) {
  const poster = usePoster(look.poster);
  const found = look.found ? [look.found, look.year ? `(${look.year})` : ''].filter(Boolean).join(' ') : null;
  return <Row picture={poster} found={found} name={look.name} reasons={look.reasons.map(reasonOf).filter(Boolean)} {...rest} />;
}

function AlbumRow({ look, onCompare, ...rest }: { look: AlbumLook; busy: boolean; onOk: () => void; onCompare: () => void; onFind: () => void }) {
  const cover = useCover(look.albumId);
  const found = look.found ? [strings.album.foundAs(look.found, look.foundArtist), look.year ? `(${look.year})` : ''].filter(Boolean).join(' ') : null;
  const here = [look.name, look.artist].filter(Boolean).join(' · ');
  return <Row picture={cover} square found={found} name={here} reasons={reasonsOf(look.reasons)} onCompare={look.found ? onCompare : undefined} {...rest} />;
}

/**
 * "Needs a look": unsure matches and what nothing was found for, each to confirm or to find, one after the other.
 * Films and series, albums, or artists (`kind`): each has its own list, opened from its own part of Settings → Online. An
 * album that was taken for one is held beside it, song by song, and the next one opens by itself (ux.md §6).
 */
export function LookDialog({ kind = 'titles', ...rest }: { open: boolean; kind?: 'titles' | 'albums' | 'artists'; onClose: () => void }) {
  return kind === 'artists' ? <ArtistLookDialog {...rest} /> : <Looks kind={kind} {...rest} />;
}

function Looks({ open, kind, onClose }: { open: boolean; kind: 'titles' | 'albums'; onClose: () => void }) {
  const [titles, setTitles] = useState<Look[] | null>(null);
  const [albums, setAlbums] = useState<AlbumLook[] | null>(null);
  const [busy, setBusy] = useState(false);
  // An answer that could not be kept, said above Done until the next try.
  const [problem, setProblem] = useState('');
  const [finding, setFinding] = useState<MatchTarget | null>(null);
  const [findingAlbum, setFindingAlbum] = useState<AlbumTarget | null>(null);
  /** The album that is held beside the one it was taken for, and its place among those: the next takes it once it is answered. */
  const [comparing, setComparing] = useState<{ key: string; at: number } | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const read = useCallback(
    () => (kind === 'albums' ? albumLookList().then(setAlbums, () => setAlbums([])) : lookList().then(setTitles, () => setTitles([]))),
    [kind],
  );
  useEffect(() => {
    if (open) void read();
    else {
      setTitles(null);
      setAlbums(null);
      setComparing(null);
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
  const waiting = useMemo(() => (albums ?? []).filter((l) => l.found), [albums]);
  const compared = comparing ? (waiting.find((l) => l.key === comparing.key) ?? waiting[comparing.at] ?? waiting[0]) : undefined;
  const at = compared ? waiting.indexOf(compared) : -1;
  const step = (by: 1 | -1) => {
    const next = (at + by + waiting.length) % waiting.length;
    setComparing({ key: waiting[next].key, at: next });
  };
  const back = () => {
    setComparing(null);
    // The list again, at the album it was left from.
    const row = albums?.findIndex((l) => l.key === compared?.key) ?? -1;
    window.requestAnimationFrame(() => list.current?.querySelectorAll('[role="listitem"]')[row]?.querySelector<HTMLElement>('button')?.focus());
  };
  return (
    <>
      <Modal isOpen={open && !finding && !findingAlbum} title={strings.look.title} description={compared ? strings.album.compare.title : kind === 'albums' ? strings.album.look.about : strings.look.about} onClose={onClose} dismissible size={compared ? 'xl' : 'lg'}>
        <ModalForm as="div">
          {compared ? (
            <AlbumCompare
              target={compared}
              description={strings.album.compare.place(at + 1, waiting.length)}
              onStep={waiting.length > 1 ? step : undefined}
              onRight={() => {
                setComparing({ key: compared.key, at });
                setAlbums((all) => all?.filter((x) => x.key !== compared.key) ?? null);
              }}
              onOther={() => {
                setComparing({ key: compared.key, at });
                setFindingAlbum({ key: compared.key, ...searchOf(compared.name, compared.artist) });
              }}
            >
              <Button onClick={back}>{strings.album.compare.back}</Button>
              <Button disabled={waiting.length < 2} onClick={() => step(1)}>
                {strings.album.compare.next}
              </Button>
            </AlbumCompare>
          ) : items === null ? (
            <Reading size="sm">{strings.look.reading}</Reading>
          ) : items.length === 0 ? (
            <EmptyState size="sm" icon={<IconCheck />} title={strings.look.done} />
          ) : (
            <div ref={list} role="list" className="mp-rows mp-look-list" aria-label={strings.look.title}>
              {kind === 'albums'
                ? (albums ?? []).map((l) => (
                    <AlbumRow
                      key={l.key}
                      look={l}
                      busy={busy}
                      onOk={() => okAlbum(l)}
                      onCompare={() => {
                        setProblem('');
                        setComparing({ key: l.key, at: waiting.indexOf(l) });
                      }}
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
          {compared ? undefined : (
            <>
              <Problem>{problem}</Problem>
              <ActionRow>
                <Button variant="primary" onClick={onClose}>
                  {strings.organise.done}
                </Button>
              </ActionRow>
            </>
          )}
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
