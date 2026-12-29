import { useCallback, useEffect, useState } from 'react';
import { ActionRow, Button, Chip, EmptyState, FormHint, IconCheck, IconUser, ListRow, Modal, ModalForm } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { artistLookOk, artistLooks, artistReasons, artistsAreTwo, joinArtists, partArtists, personLine, searchArtists, setArtistMatch, type AlikeArtists, type ArtistLooks, type ArtistSide, type Person, type UnsureArtist } from './artistLookup';
import { FindDialog } from './FindDialog';
import { lookupFailure } from './musicLookup';
import { refreshOnline } from './online';
import { Problem } from './Problem';
import { Reading } from './States';

const words = strings.artist;

/** "Not the right artist?", asked about an artist by the name the library has. */
export function ArtistMatchDialog({ name, onClose }: { name: string | null; onClose: () => void }) {
  return (
    <FindDialog<Person>
      about={name}
      start={[name ?? '']}
      fields={[{ label: words.match.label }]}
      words={words.match}
      icon={<IconUser size={18} />}
      row={(p) => ({ title: p.name, description: personLine(p) })}
      search={([typed]) => searchArtists(typed)}
      choose={(id) => setArtistMatch(name ?? '', id)}
      onClose={onClose}
    />
  );
}

const much = (a: ArtistSide) => strings.music.artistFacts(a.albums, a.songs);

function UnsureRow({ look, busy, onOk, onFind }: { look: UnsureArtist; busy: boolean; onOk: () => void; onFind: () => void }) {
  return (
    <ListRow
      as="div"
      role="listitem"
      icon={<IconUser size={18} />}
      title={look.person.name}
      description={personLine(look.person)}
      actions={
        <>
          <Button size="sm" disabled={busy} onClick={onOk}>
            {strings.look.right}
          </Button>
          <Button size="sm" variant="tonal" disabled={busy} onClick={onFind}>
            {strings.look.find}
          </Button>
        </>
      }
    >
      <FormHint className="mp-look-here">{words.look.here(look.here.name, much(look.here))}</FormHint>
      {artistReasons(look.reasons).map((r) => (
        <Chip key={r} tone="accent">
          {r}
        </Chip>
      ))}
    </ListRow>
  );
}

function AlikeRow({ pair, busy, onJoin, onTwo }: { pair: AlikeArtists; busy: boolean; onJoin: () => void; onTwo: () => void }) {
  return (
    <ListRow
      as="div"
      role="listitem"
      icon={<IconUser size={18} />}
      title={words.look.pair(pair.from.name, pair.to.name)}
      description={words.look.much(much(pair.from), much(pair.to), pair.to.name)}
      actions={
        <>
          <Button size="sm" disabled={busy} onClick={onTwo}>
            {words.look.two}
          </Button>
          <Button size="sm" variant="tonal" disabled={busy} onClick={onJoin}>
            {words.look.join}
          </Button>
        </>
      }
    />
  );
}

/** "Needs a look", for artists: the ones the app is not sure of, then the names that are probably one artist. */
export function ArtistLookDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const notify = useNotify();
  const [looks, setLooks] = useState<ArtistLooks | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState('');
  const [finding, setFinding] = useState<string | null>(null);
  const read = useCallback(() => artistLooks().then(setLooks, () => setLooks({ unsure: [], alike: [] })), []);
  useEffect(() => {
    if (open) void read();
    else {
      setLooks(null);
      setProblem('');
    }
  }, [open, read]);
  /** Does something about one of them, then reads the list again: joining two may settle others. */
  const act = (what: () => Promise<unknown>) => {
    setBusy(true);
    setProblem('');
    void what()
      .then(read, (e) => setProblem(lookupFailure(e)))
      .finally(() => setBusy(false));
  };
  const join = (p: AlikeArtists) =>
    act(async () => {
      const joined = await joinArtists(p.from.name, p.to.name);
      const undo = () => void partArtists(joined).then(() => { void refreshOnline(); notify(words.look.parted, 'success'); void read(); }, (e) => notify(lookupFailure(e), 'error'));
      notify(words.look.joined(p.from.name, p.to.name), 'success', { action: { label: strings.removed.undo, onClick: undo } });
      void refreshOnline();
    });
  const { unsure = [], alike = [] } = looks ?? {};
  return (
    <>
      <Modal isOpen={open && finding === null} title={strings.look.title} description={words.look.about} onClose={onClose} dismissible size="lg">
        <ModalForm as="div">
          {looks === null ? (
            <Reading size="sm">{strings.look.reading}</Reading>
          ) : unsure.length + alike.length === 0 ? (
            <EmptyState size="sm" icon={<IconCheck />} title={strings.look.done} />
          ) : (
            <div className="mp-look-list mp-artist-looks">
              {unsure.length > 0 ? (
                <section>
                  <h3 className="mp-heading-sm">{words.look.unsure}</h3>
                  <div role="list" className="mp-rows" aria-label={words.look.unsure}>
                    {unsure.map((l) => (
                      <UnsureRow key={l.here.name} look={l} busy={busy} onOk={() => act(() => artistLookOk(l.here.name))} onFind={() => setFinding(l.here.name)} />
                    ))}
                  </div>
                </section>
              ) : undefined}
              {alike.length > 0 ? (
                <section>
                  <h3 className="mp-heading-sm">{words.look.same}</h3>
                  <div role="list" className="mp-rows" aria-label={words.look.same}>
                    {alike.map((p) => (
                      <AlikeRow key={`${p.from.name}\n${p.to.name}`} pair={p} busy={busy} onJoin={() => join(p)} onTwo={() => act(() => artistsAreTwo(p.from.name, p.to.name))} />
                    ))}
                  </div>
                </section>
              ) : undefined}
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
      <ArtistMatchDialog
        name={finding}
        onClose={() => {
          setFinding(null);
          void read();
        }}
      />
    </>
  );
}
