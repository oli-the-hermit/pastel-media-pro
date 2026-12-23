import { useEffect, useMemo, useState, type FormEvent } from 'react';
import { FormActions, Modal, ModalForm, PicturePicker, type PictureOption } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { coverHere, coverOnline, coverPick, coversGet, type CoverChoices } from './albumCovers';
import { coversCleared, usePosters } from './library';
import { pictureOpen, pictureProblem, type Made, type PickSource } from './pictures';
import { Problem } from './Problem';
import { Failed, Reading } from './States';

/** The album whose cover is chosen. */
export interface CoverTarget {
  id: string;
  name: string;
}

const words = strings.album.cover;
/** The tile's value for the cover shown now, and for the automatic one behind a pick. */
const NOW = 'now';
const AUTOMATIC = 'automatic';
const ONLINE = 'online';
const nameOf = (source: string | null) => (source?.startsWith('here:') ? words.here : source === ONLINE ? words.online : source === 'own' ? strings.pictures.yours : strings.pictures.automatic);

function CoverForm({ target, onClose }: { target: CoverTarget; onClose: () => void }) {
  const notify = useNotify();
  const { id } = target;
  const [state, setState] = useState<CoverChoices | 'failed' | null>(null);
  /** Those that are here, by their id: made ready one after another; `null` for one that is no picture. */
  const [here, setHere] = useState<Record<string, Made | null>>({});
  const [online, setOnline] = useState<Made | null>(null);
  const [mine, setMine] = useState<Made[]>([]);
  const [chosen, setChosen] = useState<string>(NOW);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState('');
  const [tries, setTries] = useState(0);
  useEffect(() => {
    let alive = true;
    void coversGet(id).then(
      (choices) => {
        if (!alive) return;
        setState(choices);
        for (const c of choices.here) void coverHere(id, c.id).then((made) => alive && setHere((all) => ({ ...all, [c.id]: made })));
        if (choices.online) void coverOnline(id).then((made) => alive && setOnline(made));
      },
      () => alive && setState('failed'),
    );
    return () => {
      alive = false;
    };
  }, [id, tries]);

  const choices = state === 'failed' ? null : state;
  const hashes = useMemo(
    () => [choices?.current, choices?.automatic, online?.hash, ...(choices?.here ?? []).map((c) => here[c.id]?.hash), ...mine.map((m) => m.hash)].filter((h): h is string => !!h),
    [choices, online, here, mine],
  );
  const urls = usePosters(hashes);
  const urlOf = (hash: string | null | undefined) => (hash ? urls[hashes.indexOf(hash)] : null);

  if (state === null) return <Reading size="sm">{strings.pictures.reading}</Reading>;
  if (!choices) {
    const again = () => {
      setState(null);
      setTries((n) => n + 1);
    };
    return <Failed size="sm" onRetry={again}>{words.failed}</Failed>;
  }

  const options: PictureOption[] = [];
  /** What each tile picks. */
  const picks = new Map<string, PickSource>([[AUTOMATIC, { from: 'automatic' }]]);
  /** The same picture twice (beside the songs and inside them) is one tile. */
  const seen = new Set<string>();
  const add = (value: string, made: Made, label: string, caption: string) => {
    if (seen.has(made.hash)) return;
    seen.add(made.hash);
    picks.set(value, { from: 'made', hash: made.hash });
    options.push({ value, label: words.label(label, made.width, made.height), image: urlOf(made.hash), caption });
  };
  if (choices.current) options.push({ value: NOW, label: strings.pictures.shownNow, image: urlOf(choices.current), badge: strings.pictures.now, caption: choices.own ? nameOf(choices.source) : strings.pictures.automatic });
  if (choices.own) options.push({ value: AUTOMATIC, label: strings.pictures.theAutomatic, image: urlOf(choices.automatic), badge: strings.pictures.automatic, caption: strings.pictures.useAutomatic });
  for (const c of choices.here) {
    const made = here[c.id];
    const caption = c.name ?? words.inSong;
    if (made === undefined) options.push({ value: `wait:${c.id}`, label: caption, caption });
    else if (made) add(`here:${c.id}`, made, caption, caption);
  }
  if (online) add(ONLINE, online, words.online, words.online);
  for (const m of mine) add(`own:${m.hash}`, m, strings.pictures.yours, strings.pictures.yours);
  const source = picks.get(chosen);

  const failed = (e: unknown) => setProblem(pictureProblem(e));
  const open = () => {
    setBusy(true);
    setProblem('');
    void pictureOpen('cover')
      .then((made) => {
        if (!made) return;
        setMine((all) => (all.some((m) => m.hash === made.hash) ? all : [...all, made]));
        setChosen(`own:${made.hash}`);
      }, failed)
      .finally(() => setBusy(false));
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (busy || !source) return;
    setBusy(true);
    setProblem('');
    void coverPick(id, source)
      .then(() => {
        // Every tile of this album, and the player, ask for its cover again.
        coversCleared();
        notify(strings.pictures.saved, 'success');
        onClose();
      }, failed)
      .finally(() => setBusy(false));
  };
  return (
    <ModalForm onSubmit={submit}>
      <div className="mp-pictures">
        <PicturePicker
          options={options}
          value={chosen}
          // One that is still being read can't be picked yet.
          onChange={(value) => !value.startsWith('wait:') && setChosen(value)}
          ariaLabel={words.name}
          shape="square"
          action={{ label: strings.pictures.choose, onClick: open, disabled: busy }}
        />
      </div>
      <Problem>{problem}</Problem>
      <FormActions dirty={!!source} onCancel={onClose} primaryLabel={strings.pictures.save} primaryDisabled={busy || !source} />
    </ModalForm>
  );
}

/** "Choose a cover…", from an album's gear: every picture of it that is here, the one online, or an own image. */
export function CoverDialog({ target, onClose }: { target: CoverTarget | null; onClose: () => void }) {
  return (
    <Modal isOpen={target !== null} title={words.title} description={target?.name} onClose={onClose} size="xl">
      {target ? <CoverForm key={target.id} target={target} onClose={onClose} /> : undefined}
    </Modal>
  );
}
