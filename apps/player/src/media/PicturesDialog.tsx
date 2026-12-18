import { useEffect, useMemo, useState, type FormEvent } from 'react';
import { Button, FormActions, Modal, ModalForm, PicturePicker, SegmentedControl, type PictureOption, type PictureShape } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import type { EditTarget } from './EditDialog';
import { usePosters } from './library';
import { frameMoments, pictureFrames, pictureOpen, picturePick, picturesGet, previewOf, type Made, type PickSource, type PictureRole, type PictureState, type Preview, type Tone } from './pictures';
import { Problem } from './Problem';
import { Failed, Reading } from './States';

const SHAPES: Record<PictureRole, PictureShape> = { poster: 'poster', backdrop: 'wide', logo: 'logo', still: 'wide' };
/** The tile's value for the picture shown now, and for the automatic one behind a pick. */
const NOW = 'now';
const AUTOMATIC = 'automatic';

/** The surface a logo reads on: the other one than its own tone. */
const surfaceOf = (tone: Tone | null | undefined): PictureOption['on'] => (tone === 'light' ? 'dark' : tone === 'dark' ? 'light' : undefined);
/** Where a picked picture came from, in a few words. */
const sourceName = (source: string | null) => (source?.startsWith('tmdb:') ? strings.pictures.tmdb : source?.startsWith('frame:') ? strings.pictures.frame : source === 'own' ? strings.pictures.yours : strings.pictures.automatic);
const languageName = (lang: string | null) => (lang ? lang.toUpperCase() : strings.pictures.noWords);
/** What a tile's value says to pick. */
const sourceOf = (value: string): PickSource | null =>
  value === AUTOMATIC ? { from: 'automatic' } : value.startsWith('tmdb:') ? { from: 'tmdb', path: value.slice(5) } : value.startsWith('made:') ? { from: 'made', hash: value.slice(5) } : null;

function PicturesForm({ target, only, onClose }: { target: EditTarget; only?: PictureRole; onClose: () => void }) {
  const notify = useNotify();
  const [state, setState] = useState<PictureState[] | 'failed' | null>(null);
  const [role, setRole] = useState<PictureRole | null>(null);
  /** The tile chosen for each picture; none means the one shown now. */
  const [chosen, setChosen] = useState<Partial<Record<PictureRole, string>>>({});
  /** Frames and images of the person's own, made here to choose from. */
  const [made, setMade] = useState<Partial<Record<PictureRole, Made[]>>>({});
  const [batches, setBatches] = useState<Partial<Record<PictureRole, number>>>({});
  const [previews, setPreviews] = useState<Record<string, Preview | null>>({});
  const [busy, setBusy] = useState<'frames' | 'open' | 'save' | null>(null);
  // What could not be done (an image too large, no frame to make, a failed save), said above the buttons until the next try.
  const [problem, setProblem] = useState('');
  /** Counts the Try agains: each reads the pictures once more. */
  const [tries, setTries] = useState(0);
  const { kind, key } = target;
  useEffect(() => {
    let alive = true;
    void picturesGet({ kind, key }).then(
      (s) => {
        if (!alive) return;
        // One picture only (a clip's, from its tile): the others are not offered. A title without it shows them all.
        const one = only ? s.filter((r) => r.role === only) : [];
        const offered = one.length ? one : s;
        setState(offered);
        setRole(offered[0]?.role ?? null);
      },
      () => alive && setState('failed'),
    );
    return () => {
      alive = false;
    };
  }, [kind, key, only, tries]);

  const roles = state !== null && state !== 'failed' ? state : null;
  const shown = roles?.find((r) => r.role === role) ?? null;
  // TMDB's others of the picture that is open, small: asked for as they are shown, a few at a time.
  const wanted = shown ? shown.tmdb.map((o) => o.path).join('\n') : '';
  useEffect(() => {
    if (!role || !wanted) return;
    let alive = true;
    for (const path of wanted.split('\n')) void previewOf(role, path).then((p) => alive && setPreviews((known) => ({ ...known, [`${role}:${path}`]: p })));
    return () => {
      alive = false;
    };
  }, [role, wanted]);

  const hashes = useMemo(() => (shown ? [shown.current, shown.automatic, ...(made[shown.role] ?? []).map((m) => m.hash)] : []), [shown, made]);
  const urls = usePosters(hashes);
  const urlOf = (hash: string | null) => (hash ? (urls[hashes.indexOf(hash)] ?? undefined) : null);

  const failed = (e: unknown) => {
    const why = String(e);
    setProblem(why === 'too-large' ? strings.pictures.tooLarge : why === 'not-a-picture' ? strings.pictures.notPicture : why === 'picture-gone' ? strings.pictures.gone : strings.match.failed(why));
  };
  /** Frames of the video for one of the pictures, at other moments each time. `quiet`: nobody asked, so nothing is said when none can be made. */
  const makeFrames = (of: PictureRole, quiet: boolean) => {
    const batch = batches[of] ?? 0;
    setBusy('frames');
    if (!quiet) setProblem('');
    setBatches((b) => ({ ...b, [of]: batch + 1 }));
    void pictureFrames({ kind, key }, of, frameMoments(batch))
      .then(
        (pictures) => {
          if (pictures.length === 0 && !quiet) setProblem(strings.pictures.noFrames);
          setMade((all) => {
            // The same picture twice is one tile: a still scene gives the same frame at several moments, and one
            // already offered may come again.
            const had = all[of] ?? [];
            const fresh = pictures.filter((p, i) => !had.some((m) => m.hash === p.hash) && pictures.findIndex((q) => q.hash === p.hash) === i);
            return { ...all, [of]: [...had, ...fresh] };
          });
        },
        (e) => (quiet ? undefined : failed(e)),
      )
      .finally(() => setBusy(null));
  };
  // The picture that is open is one the app took from the video by itself, or the title has none: other frames are
  // made at once, to choose among (the user's fix of 2026-12-07). Once for each picture; more are the button's.
  const lacking = shown !== null && shown.frames && (shown.made || !shown.current) && batches[shown.role] === undefined && busy === null;
  useEffect(() => {
    if (lacking && role) makeFrames(role, true);
    // Only when a picture that lacks one is opened: the function is made anew at every drawing.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lacking, role]);

  if (state === null) return <Reading size="sm">{strings.pictures.reading}</Reading>;
  if (!roles || !shown || !role) {
    const again = () => {
      setState(null);
      setTries((n) => n + 1);
    };
    return <Failed size="sm" onRetry={again}>{strings.pictures.failed}</Failed>;
  }

  const what = { kind, key };
  const mine = made[role] ?? [];
  const options: PictureOption[] = [];
  if (shown.current) {
    const from = shown.own ? sourceName(shown.source) : shown.made ? strings.pictures.frame : strings.pictures.automatic;
    options.push({ value: NOW, label: strings.pictures.shownNow, image: urlOf(shown.current), badge: strings.pictures.now, caption: from, on: surfaceOf(shown.tone) });
  }
  // Behind a pick: the picture that would show by itself. Choosing it lets go of the pick.
  if (shown.own) options.push({ value: AUTOMATIC, label: strings.pictures.theAutomatic, image: urlOf(shown.automatic), badge: strings.pictures.automatic, caption: strings.pictures.useAutomatic, on: surfaceOf(shown.automaticTone) });
  const ownPath = shown.source?.startsWith('tmdb:') ? shown.source.slice(5) : null;
  for (const o of shown.tmdb) {
    // The automatic one and the one picked are above already.
    if (o.path === shown.chosen || o.path === ownPath) continue;
    const preview = previews[`${role}:${o.path}`];
    options.push({
      value: `tmdb:${o.path}`,
      label: strings.pictures.tmdbLabel(languageName(o.lang), o.width, o.height),
      image: preview === undefined ? undefined : (preview?.url ?? null),
      caption: `${strings.pictures.tmdb} · ${languageName(o.lang)}`,
      on: surfaceOf(preview?.tone),
    });
  }
  for (const m of mine) {
    options.push({
      value: `made:${m.hash}`,
      label: m.at == null ? strings.pictures.yours : strings.pictures.frameAt(m.at),
      image: urlOf(m.hash),
      caption: m.at == null ? strings.pictures.yours : strings.pictures.frame,
      on: surfaceOf(m.tone),
    });
  }
  const value = chosen[role] ?? (shown.current ? NOW : null);
  const picks = roles.flatMap((r) => {
    const source = sourceOf(chosen[r.role] ?? NOW);
    return source ? [{ role: r.role, source }] : [];
  });

  const add = (pictures: Made[], pick: boolean) => {
    const fresh = pictures.filter((p) => !mine.some((m) => m.hash === p.hash));
    setMade((all) => ({ ...all, [role]: [...mine, ...fresh] }));
    if (pick && pictures[0]) setChosen((c) => ({ ...c, [role]: `made:${pictures[0].hash}` }));
  };
  const open = () => {
    setBusy('open');
    setProblem('');
    void pictureOpen(role)
      .then((picture) => picture && add([picture], true), failed)
      .finally(() => setBusy(null));
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (busy || picks.length === 0) return;
    setBusy('save');
    setProblem('');
    const work = async () => {
      for (const p of picks) await picturePick(what, p.role, p.source);
    };
    void work()
      .then(() => {
        notify(strings.pictures.saved, 'success');
        onClose();
      }, failed)
      .finally(() => setBusy(null));
  };

  return (
    <ModalForm onSubmit={submit}>
      {roles.length > 1 ? (
        <SegmentedControl options={roles.map((r) => ({ value: r.role, label: strings.pictures.roles[r.role] }))} value={role} onChange={setRole} ariaLabel={strings.pictures.role} surface={1} />
      ) : undefined}
      <div className="mp-pictures">
        <PicturePicker
          options={options}
          value={value}
          onChange={(v) => setChosen((c) => ({ ...c, [role]: v }))}
          ariaLabel={strings.pictures.roles[role]}
          shape={SHAPES[role]}
          action={{ label: strings.pictures.choose, onClick: open, disabled: busy !== null }}
        />
      </div>
      <Problem>{problem}</Problem>
      <FormActions
        dirty={picks.length > 0}
        onCancel={onClose}
        primaryLabel={strings.pictures.save}
        primaryDisabled={busy !== null || picks.length === 0}
        leading={
          shown.frames ? (
            <Button disabled={busy !== null} onClick={() => makeFrames(role, false)}>
              {busy === 'frames' ? strings.pictures.making : mine.some((m) => m.at != null) ? strings.pictures.moreFrames : strings.pictures.frames}
            </Button>
          ) : undefined
        }
      />
    </ModalForm>
  );
}

/**
 * Choose pictures: a title's poster, backdrop and logo (an episode's one picture), each among the one shown now,
 * TMDB's others, frames of the video and an image of the person's own. What they pick is theirs from then on; the
 * automatic one is offered beside it, to go back to. `only` offers one of them: a clip's picture, from its tile.
 */
export function PicturesDialog({ target, only, onClose }: { target: EditTarget | null; only?: PictureRole; onClose: () => void }) {
  return (
    <Modal isOpen={target !== null} title={only || target?.kind === 'episode' ? strings.pictures.titleOne : strings.pictures.title} description={target?.name} onClose={onClose} size="xl">
      {target ? <PicturesForm key={`${target.kind}:${target.key}`} target={target} only={only} onClose={onClose} /> : undefined}
    </Modal>
  );
}
