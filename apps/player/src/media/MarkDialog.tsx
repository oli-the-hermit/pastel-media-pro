import { useEffect, useMemo, useState, type FormEvent } from 'react';
import { Button, Checkbox, Field, FormActions, FormHint, FormRow, ListPickerPanel, Modal, ModalForm, SegmentedControl, Select, TextArea, TextInput, TruncatedText } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { editSave, folderOf, forgetExtra, guessNumbers, markVideos, setClipKind, setExtra, unmarkVideo, type EditChange, type MarkKind, type MarkedFile } from './corrections';
import { useLibrary, type ClipKind, type LibSeries, type LibVideo } from './library';
import { CLIP_KINDS, isClip, videoName } from './streaming';
import { filesOf } from './parts';
import { Problem } from './Problem';

/** What a file can be said to be here: what `corrections.rs` marks, and a film's extra (`clips.rs`). */
type Said = MarkKind | 'extra';
const KINDS = (['movie', 'episode', 'clip', 'extra'] as const).map((value) => ({ value, label: strings.mark.kinds[value] }));
const CLIP_OPTIONS = [{ value: 'none', label: strings.clips.notSaid }, ...CLIP_KINDS.map((k) => ({ value: k as string, label: strings.clips.one[k] }))];

const numberOf = (text: string): number | null => (/^\d{1,4}$/.test(text.trim()) ? Number(text.trim()) : null);
const textOf = (n: number | null | undefined) => (n == null ? '' : String(n));

/** The series an episode joins: one of the library's (its key) or a new one (only its name). */
interface Into {
  key: string | null;
  name: string;
}

/** Another file of the same folder, offered to join the series too. */
interface Other {
  path: string;
  fileName: string;
  checked: boolean;
  episode: string;
}

const sameName = (a: string, b: string) => a.trim().toLocaleLowerCase() === b.trim().toLocaleLowerCase();

/** A series among the films an extra can belong to (those are named by a file's path). */
const SERIES = 'series:';

/**
 * The form itself: on its own in "Change type" (`MarkDialog`), and as the Type tab of Edit details (`EditDialog`).
 */
export function MarkForm({ video, series, chosen: picked, episode: asEpisode, named = false, onClose, onDone }: {
  video: LibVideo;
  series?: LibSeries;
  episode?: boolean;
  /** The dialog already says the file's name under its title: the form leaves its own line out. */
  named?: boolean;
  /** Other files the same is said of: they are ticked, in place of those of the folder. */
  chosen?: { path: string; fileName: string }[];
  onClose: () => void;
  onDone?: (seriesKey: string | null) => void;
}) {
  const notify = useNotify();
  const library = useLibrary(true);
  const [kind, setKind] = useState<Said>(series || picked || asEpisode ? 'episode' : video.extraKind ? 'extra' : isClip(video) ? 'clip' : 'movie');
  // A clip's kind, and the film an extra belongs to (by one of its files).
  const [clipKind, setKindOfClip] = useState<string>(video.clipKind ?? 'none');
  const [host, setHost] = useState<string | null>(null);
  // What it is taken for, not what Edit details shows it as: a name written there never becomes what it is looked up by.
  const called = video.said ?? video;
  const [title, setTitle] = useState(video.marked && !series ? called.title : '');
  const [year, setYear] = useState(video.marked && !series ? textOf(called.year) : '');
  const [into, setInto] = useState<Into | null>(series?.key ? { key: series.key, name: series.title } : null);
  const [about, setAbout] = useState('');
  const guess = useMemo(() => guessNumbers(video.fileName), [video.fileName]);
  const [season, setSeason] = useState(textOf(video.season ?? guess.season ?? 1));
  const [episode, setEpisode] = useState(textOf(video.episode ?? guess.episode));
  const [withOthers, setWithOthers] = useState(!!picked && picked.length > 0);
  const [others, setOthers] = useState<Other[]>([]);
  const [busy, setBusy] = useState(false);
  // A save that failed, said above the buttons until the next try.
  const [problem, setProblem] = useState('');

  // The other files of its folder that are not in a series: often the rest of it.
  useEffect(() => {
    if (!library) return;
    const here = folderOf(video.path);
    const files = picked ?? library.movies.flatMap((m): { path: string; fileName: string }[] => filesOf(m)).filter((m) => m.path !== video.path && folderOf(m.path) === here);
    setOthers(
      files
        .map((m) => ({ path: m.path, fileName: m.fileName, checked: true, episode: textOf(guessNumbers(m.fileName).episode) }))
        .sort((a, b) => a.fileName.localeCompare(b.fileName, undefined, { numeric: true })),
    );
  }, [library, video.path, picked]);

  const all = library?.series ?? [];
  const options = [
    ...(into && into.key === null ? [{ value: `new:${into.name}`, label: into.name, meta: strings.mark.newSeries }] : []),
    ...all.filter((s) => s.key).map((s) => ({ value: s.key as string, label: s.title || strings.videos.unknownSeries, meta: strings.videos.episodes(s.episodes.length) })),
  ];
  const chosen = into ? (into.key ?? `new:${into.name}`) : null;
  const pick = (value: string, on: boolean) => {
    const s = on ? all.find((x) => x.key === value) : undefined;
    setInto(s ? { key: s.key ?? null, name: s.title } : null);
  };
  const create = (name: string) => {
    const there = all.find((s) => sameName(s.title, name));
    setInto(there ? { key: there.key ?? null, name: there.title } : { key: null, name });
  };

  // What an extra can belong to: every film of the library but this file, and every series (by one of its episodes
  // that is not this file).
  const films = useMemo(
    () =>
      [
        ...(library?.movies ?? []).filter((m) => !isClip(m) && m.path !== video.path).map((m) => ({ value: m.path, label: videoName(m), meta: m.year ? String(m.year) : strings.versions.film })),
        ...(library?.series ?? [])
          .filter((s) => s.key && s.episodes.some((e) => e.path !== video.path))
          .map((s) => ({ value: `${SERIES}${s.key}`, label: s.title || strings.videos.unknownSeries, meta: strings.versions.series })),
      ].sort((a, b) => a.label.localeCompare(b.label)),
    [library, video.path],
  );
  /** The file that names what was picked: a film's own, or an episode of the series. */
  const hostPath = (picked: string): string | null =>
    picked.startsWith(SERIES) ? (all.find((s) => s.key === picked.slice(SERIES.length))?.episodes.find((e) => e.path !== video.path)?.path ?? null) : picked;

  const failed = (e: unknown) => setProblem(strings.match.failed(String(e)));
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (busy || (kind === 'episode' && !into) || (kind === 'extra' && !host)) return;
    setBusy(true);
    setProblem('');
    const work = async () => {
      if (kind === 'extra') {
        // An episode leaves its series first: an extra is a film's, and is played as a clip.
        if (series) await markVideos([{ path: video.path, season: null, episode: null }], { kind: 'clip', title: null, year: null, series: null });
        const of = host ? hostPath(host) : null;
        if (!of) throw new Error(strings.mark.hostGone);
        await setExtra(video.path, of);
        return null;
      }
      if (kind !== 'episode' || !into) {
        // A film's copies are one title: what is said of one is said of all.
        const paths = kind === 'movie' ? filesOf(video).map((f) => f.path) : [video.path];
        await markVideos(paths.map((path) => ({ path, season: null, episode: null })), { kind, title: title.trim() || null, year: numberOf(year), series: null });
        // A clip's kind is the person's from here on; "Not said" lets the app say.
        if (kind === 'clip') await setClipKind(paths, clipKind === 'none' ? null : (clipKind as ClipKind));
        // Said to be a film or a clip: it is no extra, whatever its name says.
        if (video.extraKind) await setExtra(video.path, null);
        return null;
      }
      // An episode's copies are one episode: what is said of one is said of all. A film's files are not said to be
      // one episode together: they are often several, taken for its versions.
      const copies = series ? filesOf(video).map((f) => f.path) : [video.path];
      const files: MarkedFile[] = (copies.includes(video.path) ? copies : [video.path]).map((path) => ({ path, season: numberOf(season), episode: numberOf(episode) }));
      if (withOthers) for (const o of others) if (o.checked) files.push({ path: o.path, season: numberOf(season), episode: numberOf(o.episode) });
      const key = await markVideos(files, { kind, title: into.name, year: null, series: into.key });
      // A new series' year and description are the person's own words about it (Edit details has them from now on).
      const own: EditChange[] = [];
      if (/^(18[7-9]\d|19\d\d|20\d\d|2100)$/.test(year.trim())) own.push({ field: 'year', value: year.trim() });
      if (about.trim()) own.push({ field: 'overview', value: about.trim() });
      if (key && into.key === null && own.length > 0) await editSave({ kind: 'show', key }, own);
      return key;
    };
    void work()
      .then((key) => {
        notify(strings.mark.saved, 'success');
        onDone?.(key);
        onClose();
      }, failed)
      .finally(() => setBusy(false));
  };
  const back = () => {
    setBusy(true);
    setProblem('');
    void unmarkVideo(video.path)
      .then(() => forgetExtra(video.path))
      .then(() => {
        notify(strings.mark.saved, 'success');
        onDone?.(null);
        onClose();
      }, failed)
      .finally(() => setBusy(false));
  };

  return (
    <ModalForm onSubmit={submit}>
      {named ? undefined : <FormHint>{video.fileName}</FormHint>}
      <SegmentedControl options={KINDS} value={kind} onChange={setKind} ariaLabel={strings.mark.kind} surface={1} />
      {kind === 'episode' ? (
        <>
          <Field label={strings.mark.series} group>
            <ListPickerPanel
              label={strings.mark.seriesSearch}
              options={options}
              stateOf={(value) => value === chosen}
              onChange={pick}
              onCreate={create}
            />
          </Field>
          {into && into.key === null ? (
            <>
              <Field label={strings.mark.year} labelHint={strings.mark.optional}>
                <TextInput value={year} onChange={(e) => setYear(e.target.value)} inputMode="numeric" maxLength={4} />
              </Field>
              <Field label={strings.mark.about} labelHint={strings.mark.optional}>
                <TextArea value={about} onChange={(e) => setAbout(e.target.value)} rows={3} maxLength={2000} />
              </Field>
            </>
          ) : undefined}
          <FormRow>
            <Field label={strings.mark.season}>
              <TextInput value={season} onChange={(e) => setSeason(e.target.value)} inputMode="numeric" maxLength={3} />
            </Field>
            <Field label={strings.mark.episode}>
              <TextInput value={episode} onChange={(e) => setEpisode(e.target.value)} inputMode="numeric" maxLength={4} />
            </Field>
          </FormRow>
          <FormHint>{strings.mark.seasonHint}</FormHint>
          {others.length > 0 ? (
            <>
              <Checkbox checked={withOthers} onChange={setWithOthers} label={strings.mark.others(others.length)} />
              {withOthers ? (
                <div role="list" className="mp-rows mp-mark-list" aria-label={strings.mark.others(others.length)}>
                  {others.map((o, i) => {
                    const change = (patch: Partial<Other>) => setOthers(others.map((x, j) => (j === i ? { ...x, ...patch } : x)));
                    return (
                      <div role="listitem" key={o.path} className="mp-mark-row">
                        <Checkbox checked={o.checked} onChange={(checked) => change({ checked })} label={<TruncatedText>{o.fileName}</TruncatedText>} />
                        <TextInput
                          value={o.episode}
                          onChange={(e) => change({ episode: e.target.value })}
                          disabled={!o.checked}
                          inputMode="numeric"
                          maxLength={4}
                          aria-label={strings.mark.episodeOf(o.fileName)}
                        />
                      </div>
                    );
                  })}
                </div>
              ) : undefined}
            </>
          ) : undefined}
        </>
      ) : kind === 'extra' ? (
        <Field label={strings.clips.film} group hint={strings.mark.extraHint}>
          <ListPickerPanel label={strings.clips.findFilm} options={films} stateOf={(value) => value === host} onChange={(value, on) => setHost(on ? value : null)} />
        </Field>
      ) : (
        <>
          <Field label={strings.mark.name} labelHint={strings.mark.optional} hint={strings.mark.nameHint}>
            <TextInput value={title} onChange={(e) => setTitle(e.target.value)} placeholder={called.title} maxLength={200} />
          </Field>
          <Field label={strings.mark.year} labelHint={strings.mark.optional}>
            <TextInput value={year} onChange={(e) => setYear(e.target.value)} placeholder={textOf(called.year)} inputMode="numeric" maxLength={4} />
          </Field>
          {kind === 'clip' ? (
            <Field label={strings.clips.kind} labelHint={strings.mark.optional}>
              <Select value={clipKind} onChange={setKindOfClip} options={CLIP_OPTIONS} ariaLabel={strings.clips.kind} />
            </Field>
          ) : undefined}
        </>
      )}
      <Problem>{problem}</Problem>
      <FormActions
        dirty
        onCancel={onClose}
        primaryLabel={strings.mark.save}
        primaryDisabled={busy || (kind === 'episode' && !into) || (kind === 'extra' && !host)}
        leading={
          video.marked || video.extraKind ? (
            <Button disabled={busy} onClick={back}>
              {strings.mark.back}
            </Button>
          ) : undefined
        }
      />
    </ModalForm>
  );
}

const KINDS_MANY = (['movie', 'episode', 'clip', 'extra'] as const).map((value) => ({ value, label: strings.mark.kindsMany[value] }));

/**
 * What a whole series is: the Type tab of Edit details on a series' page (ux.md §6, revision 2026-12-11, afternoon).
 * What is chosen is said of every file of every episode at once: they are the episodes of this series or of another
 * one (with the seasons and numbers they have), films of their own, clips, or the extras of a film or a series.
 */
export function SeriesMarkForm({ series, onClose, onDone }: {
  series: LibSeries;
  onClose: () => void;
  /** They were said to be something else (the series they joined, if they did). */
  onDone?: (seriesKey: string | null) => void;
}) {
  const notify = useNotify();
  const library = useLibrary(true);
  const [kind, setKind] = useState<Said>('episode');
  const [into, setInto] = useState<Into | null>(series.key ? { key: series.key, name: series.title } : null);
  const [clipKind, setKindOfClip] = useState<string>('none');
  const [host, setHost] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // A save that failed, said above the buttons until the next try.
  const [problem, setProblem] = useState('');

  // Every file of every episode (its copies and their parts), with the season and number its episode has.
  const files = useMemo((): MarkedFile[] => series.episodes.flatMap((e) => filesOf(e).map((f) => ({ path: f.path, season: e.season ?? null, episode: e.episode ?? null }))), [series]);
  const said = useMemo(() => series.episodes.filter((e) => e.marked).flatMap((e) => filesOf(e).map((f) => f.path)), [series]);

  const all = library?.series ?? [];
  const options = [
    ...(into && into.key === null ? [{ value: `new:${into.name}`, label: into.name, meta: strings.mark.newSeries }] : []),
    ...all.filter((s) => s.key).map((s) => ({ value: s.key as string, label: s.title || strings.videos.unknownSeries, meta: strings.videos.episodes(s.episodes.length) })),
  ];
  const chosen = into ? (into.key ?? `new:${into.name}`) : null;
  const pick = (value: string, on: boolean) => {
    const s = on ? all.find((x) => x.key === value) : undefined;
    setInto(s ? { key: s.key ?? null, name: s.title } : null);
  };
  const create = (name: string) => {
    const there = all.find((s) => sameName(s.title, name));
    setInto(there ? { key: there.key ?? null, name: there.title } : { key: null, name });
  };

  // What extras can belong to: every film of the library, and every other series (by one of its episodes).
  const hosts = useMemo(
    () =>
      [
        ...(library?.movies ?? []).filter((m) => !isClip(m)).map((m) => ({ value: m.path, label: videoName(m), meta: m.year ? String(m.year) : strings.versions.film })),
        ...(library?.series ?? [])
          .filter((s) => s.key && s.key !== series.key && s.episodes.length > 0)
          .map((s) => ({ value: `${SERIES}${s.key}`, label: s.title || strings.videos.unknownSeries, meta: strings.versions.series })),
      ].sort((a, b) => a.label.localeCompare(b.label)),
    [library, series.key],
  );
  const hostPath = (picked: string): string | null => (picked.startsWith(SERIES) ? (all.find((s) => s.key === picked.slice(SERIES.length))?.episodes[0]?.path ?? null) : picked);

  // They are this series' episodes already: only something else is a change.
  const changed = !(kind === 'episode' && !!into && into.key !== null && into.key === series.key);
  const ready = changed && !(kind === 'episode' && !into) && !(kind === 'extra' && !host);

  const failed = (e: unknown) => setProblem(strings.match.failed(String(e)));
  const run = (work: Promise<string | null>) => {
    setBusy(true);
    setProblem('');
    void work
      .then((key) => {
        notify(strings.mark.saved, 'success');
        onDone?.(key);
        onClose();
      }, failed)
      .finally(() => setBusy(false));
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (busy || !ready) return;
    const paths = files.map((f) => f.path);
    const alone = paths.map((path) => ({ path, season: null, episode: null }));
    const work = async (): Promise<string | null> => {
      if (kind === 'episode') return into ? markVideos(files, { kind, title: into.name, year: null, series: into.key }) : null;
      if (kind === 'extra') {
        const of = host ? hostPath(host) : null;
        if (!of) throw new Error(strings.mark.hostGone);
        // They leave their series first: an extra is a film's or a series', and is played as a clip.
        await markVideos(alone, { kind: 'clip', title: null, year: null, series: null });
        for (const path of paths) await setExtra(path, of);
        return null;
      }
      await markVideos(alone, { kind, title: null, year: null, series: null });
      // A clip's kind is the person's from here on; "Not said" lets the app say.
      if (kind === 'clip') await setClipKind(paths, clipKind === 'none' ? null : (clipKind as ClipKind));
      return null;
    };
    run(work());
  };
  const back = () =>
    run(
      (async () => {
        for (const path of said) {
          await unmarkVideo(path);
          await forgetExtra(path);
        }
        return null;
      })(),
    );

  return (
    <ModalForm onSubmit={submit}>
      <FormHint>{strings.mark.allOf(series.episodes.length)}</FormHint>
      <SegmentedControl options={KINDS_MANY} value={kind} onChange={setKind} ariaLabel={strings.mark.kindMany} surface={1} />
      {kind === 'episode' ? (
        <Field label={strings.mark.series} group hint={strings.mark.seriesKeep}>
          <ListPickerPanel label={strings.mark.seriesSearch} options={options} stateOf={(value) => value === chosen} onChange={pick} onCreate={create} />
        </Field>
      ) : kind === 'extra' ? (
        <Field label={strings.mark.hostMany} group hint={strings.mark.extrasHint}>
          <ListPickerPanel label={strings.clips.findFilm} options={hosts} stateOf={(value) => value === host} onChange={(value, on) => setHost(on ? value : null)} />
        </Field>
      ) : kind === 'clip' ? (
        <>
          <FormHint>{strings.mark.clipsHint}</FormHint>
          <Field label={strings.clips.kind} labelHint={strings.mark.optional}>
            <Select value={clipKind} onChange={setKindOfClip} options={CLIP_OPTIONS} ariaLabel={strings.clips.kind} />
          </Field>
        </>
      ) : (
        <FormHint>{strings.mark.filmsHint}</FormHint>
      )}
      <Problem>{problem}</Problem>
      <FormActions
        dirty={changed}
        onCancel={onClose}
        primaryLabel={strings.mark.save}
        primaryDisabled={busy || !ready}
        leading={
          said.length > 0 ? (
            <Button disabled={busy} onClick={back}>
              {strings.mark.backMany}
            </Button>
          ) : undefined
        }
      />
    </ModalForm>
  );
}

/**
 * What a file is: a film, an episode, a clip or a film's extra, over what its name says. An episode joins one of the
 * library's series or a new one, made here with its name (and a year and a few words, if the person likes); the
 * other files of its folder can join with it. A clip can be given its kind; an extra is given its film.
 */
export function MarkDialog({ video, series, others, episode, onClose, onDone }: {
  video: LibVideo | null;
  series?: LibSeries;
  /** It opens on Episode: that is what the person said it is. */
  episode?: boolean;
  /** Other files that were picked with it. */
  others?: { path: string; fileName: string }[];
  onClose: () => void;
  onDone?: (seriesKey: string | null) => void;
}) {
  return (
    <Modal isOpen={video !== null} title={strings.mark.title} description={video?.fileName} onClose={onClose} wide>
      {video ? <MarkForm key={video.path} video={video} series={series} chosen={others} episode={episode} named onClose={onClose} onDone={onDone} /> : undefined}
    </Modal>
  );
}

