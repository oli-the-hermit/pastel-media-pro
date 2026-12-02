import { useEffect, useMemo, useState, type FormEvent } from 'react';
import { Button, Checkbox, Field, FormActions, ListPickerPanel, Modal, SegmentedControl, TextArea, TextInput } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { describeSeries, folderOf, guessNumbers, markVideos, unmarkVideo, type MarkKind, type MarkedFile } from './corrections';
import { useLibrary, type LibSeries, type LibVideo } from './library';
import { isClip } from './streaming';

const KINDS = (['movie', 'episode', 'clip'] as const).map((value) => ({ value, label: strings.mark.kinds[value] }));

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

function MarkForm({ video, series, chosen: picked, onClose, onDone }: {
  video: LibVideo;
  series?: LibSeries;
  /** Other files the same is said of: they are ticked, in place of those of the folder. */
  chosen?: { path: string; fileName: string }[];
  onClose: () => void;
  onDone?: (seriesKey: string | null) => void;
}) {
  const notify = useNotify();
  const library = useLibrary(true);
  const [kind, setKind] = useState<MarkKind>(series || picked ? 'episode' : isClip(video) ? 'clip' : 'movie');
  const [title, setTitle] = useState(video.marked && !series ? video.title : '');
  const [year, setYear] = useState(video.marked && !series ? textOf(video.year) : '');
  const [into, setInto] = useState<Into | null>(series?.key ? { key: series.key, name: series.title } : null);
  const [about, setAbout] = useState('');
  const guess = useMemo(() => guessNumbers(video.fileName), [video.fileName]);
  const [season, setSeason] = useState(textOf(video.season ?? guess.season ?? 1));
  const [episode, setEpisode] = useState(textOf(video.episode ?? guess.episode));
  const [withOthers, setWithOthers] = useState(!!picked && picked.length > 0);
  const [others, setOthers] = useState<Other[]>([]);
  const [busy, setBusy] = useState(false);

  // The other files of its folder that are not in a series: often the rest of it.
  useEffect(() => {
    if (!library) return;
    const here = folderOf(video.path);
    const files = picked ?? library.movies.flatMap((m): { path: string; fileName: string }[] => (m.versions?.length ? m.versions : [m])).filter((m) => m.path !== video.path && folderOf(m.path) === here);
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

  const failed = (e: unknown) => notify(strings.match.failed(String(e)), 'error');
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (busy || (kind === 'episode' && !into)) return;
    setBusy(true);
    const work = async () => {
      if (kind !== 'episode' || !into) {
        // A film's copies are one title: what is said of one is said of all.
        const paths = kind === 'movie' && video.versions?.length ? video.versions.map((v) => v.path) : [video.path];
        await markVideos(paths.map((path) => ({ path, season: null, episode: null })), { kind, title: title.trim() || null, year: numberOf(year), series: null });
        return null;
      }
      const files: MarkedFile[] = [{ path: video.path, season: numberOf(season), episode: numberOf(episode) }];
      if (withOthers) for (const o of others) if (o.checked) files.push({ path: o.path, season: numberOf(season), episode: numberOf(o.episode) });
      const key = await markVideos(files, { kind, title: into.name, year: null, series: into.key });
      if (key && into.key === null && (numberOf(year) != null || about.trim())) await describeSeries(key, '', numberOf(year), about);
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
    void unmarkVideo(video.path)
      .then(() => {
        notify(strings.mark.saved, 'success');
        onDone?.(null);
        onClose();
      }, failed)
      .finally(() => setBusy(false));
  };

  return (
    <form className="mp-form" onSubmit={submit}>
      <p className="mp-match-count">{video.fileName}</p>
      <SegmentedControl options={KINDS} value={kind} onChange={setKind} ariaLabel={strings.mark.kind} surface={1} />
      {kind === 'episode' ? (
        <>
          <Field label={strings.mark.series} group>
            <ListPickerPanel
              className="mp-series-picker"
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
          <div className="mp-mark-numbers">
            <Field label={strings.mark.season}>
              <TextInput value={season} onChange={(e) => setSeason(e.target.value)} inputMode="numeric" maxLength={3} />
            </Field>
            <Field label={strings.mark.episode}>
              <TextInput value={episode} onChange={(e) => setEpisode(e.target.value)} inputMode="numeric" maxLength={4} />
            </Field>
          </div>
          <p className="mp-match-count">{strings.mark.seasonHint}</p>
          {others.length > 0 ? (
            <>
              <label className="mp-mark-others">
                <Checkbox checked={withOthers} onChange={setWithOthers} />
                <span>{strings.mark.others(others.length)}</span>
              </label>
              {withOthers ? (
                <div role="list" className="mp-mark-list" aria-label={strings.mark.others(others.length)}>
                  {others.map((o, i) => {
                    const change = (patch: Partial<Other>) => setOthers(others.map((x, j) => (j === i ? { ...x, ...patch } : x)));
                    return (
                      <div role="listitem" key={o.path} className="mp-mark-row">
                        <label>
                          <Checkbox checked={o.checked} onChange={(checked) => change({ checked })} />
                          <span title={o.fileName}>{o.fileName}</span>
                        </label>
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
      ) : (
        <>
          <Field label={strings.mark.name} labelHint={strings.mark.optional} hint={strings.mark.nameHint}>
            <TextInput value={title} onChange={(e) => setTitle(e.target.value)} placeholder={video.title} maxLength={200} />
          </Field>
          <Field label={strings.mark.year} labelHint={strings.mark.optional}>
            <TextInput value={year} onChange={(e) => setYear(e.target.value)} placeholder={textOf(video.year)} inputMode="numeric" maxLength={4} />
          </Field>
        </>
      )}
      <FormActions
        dirty
        onCancel={onClose}
        primaryLabel={strings.mark.save}
        primaryDisabled={busy || (kind === 'episode' && !into)}
        leading={
          video.marked ? (
            <Button disabled={busy} onClick={back}>
              {strings.mark.back}
            </Button>
          ) : undefined
        }
      />
    </form>
  );
}

/**
 * What a file is: a film, an episode or a clip, over what its name says. An episode joins one of the library's series
 * or a new one, made here with its name (and a year and a few words, if the person likes); the other files of its
 * folder can join with it.
 */
export function MarkDialog({ video, series, others, onClose, onDone }: {
  video: LibVideo | null;
  series?: LibSeries;
  /** Other files that were picked with it. */
  others?: { path: string; fileName: string }[];
  onClose: () => void;
  onDone?: (seriesKey: string | null) => void;
}) {
  return (
    <Modal isOpen={video !== null} title={strings.mark.title} onClose={onClose} wide>
      {video ? <MarkForm key={video.path} video={video} series={series} chosen={others} onClose={onClose} onDone={onDone} /> : undefined}
    </Modal>
  );
}

function SeriesForm({ series, onClose }: { series: LibSeries; onClose: () => void }) {
  const notify = useNotify();
  const own = series.own;
  const [title, setTitle] = useState(own?.title ?? '');
  const [year, setYear] = useState(textOf(own?.year));
  const [about, setAbout] = useState(own?.overview ?? '');
  const [busy, setBusy] = useState(false);
  const dirty = title !== (own?.title ?? '') || year !== textOf(own?.year) || about !== (own?.overview ?? '');
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!series.key) return;
    setBusy(true);
    void describeSeries(series.key, title, numberOf(year), about)
      .then(
        () => {
          notify(strings.mark.saved, 'success');
          onClose();
        },
        (x) => notify(strings.match.failed(String(x)), 'error'),
      )
      .finally(() => setBusy(false));
  };
  return (
    <form className="mp-form" onSubmit={submit}>
      <Field label={strings.mark.name} hint={strings.mark.nameHint}>
        <TextInput value={title} onChange={(e) => setTitle(e.target.value)} placeholder={series.title} maxLength={200} />
      </Field>
      <Field label={strings.mark.year}>
        <TextInput value={year} onChange={(e) => setYear(e.target.value)} placeholder={textOf(series.year)} inputMode="numeric" maxLength={4} />
      </Field>
      <Field label={strings.mark.about}>
        <TextArea value={about} onChange={(e) => setAbout(e.target.value)} placeholder={series.overview ?? ''} rows={5} maxLength={2000} />
      </Field>
      <FormActions dirty={dirty} onCancel={onClose} primaryLabel={strings.mark.save} primaryDisabled={busy || !dirty} />
    </form>
  );
}

/** A series' own words, over what was found: its name, year and description. */
export function SeriesDialog({ series, onClose }: { series: LibSeries | null; onClose: () => void }) {
  return (
    <Modal isOpen={series !== null} title={strings.mark.editSeries} onClose={onClose}>
      {series ? <SeriesForm key={series.key} series={series} onClose={onClose} /> : undefined}
    </Modal>
  );
}
