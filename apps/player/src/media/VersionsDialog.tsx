import { useEffect, useMemo, useState, type FormEvent } from 'react';
import {
  ActionRow, Button, Checkbox, Combobox, Field, formatBytes, formatDuration, FormActions, FormHint, IconCopy, IconFileVideo, IconMonitor, IconSettings, IconShare, IconTrash, ListPickerPanel, MediaBadge, Menu,
  Modal, ModalForm, Notice, SegmentedControl, TextInput, tidyMenuItems, type ComboboxOption, type MenuItem,
} from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { episodeApart, joinFiles, labelVersion, moveFiles, partFiles, splitFiles } from './corrections';
import { useLibrary, usePosters, type LibSeries, type LibVersion, type LibVideo } from './library';
import { firstFew, matcher } from './listing';
import { MarkDialog } from './MarkDialog';
import { filesOf, hasFile, partsOf } from './parts';
import { quality, versionText } from './quality';
import { useRemove } from './removing';
import { seriesKey } from './saved';
import { isClip, videoName } from './streaming';
import { Problem } from './Problem';

/** A film's copies: its versions, or the only one it has. */
function copiesOf(film: LibVideo): LibVersion[] {
  if (film.versions?.length) return film.versions;
  const { id, path, fileName, width = null, height = null, size = 0, hdr, missing = false, parts } = film;
  return [{ id, path, fileName, duration: film.duration ?? null, width, height, size, hdr, missing, edition: null, parts }];
}

/** A file, as what is done to it needs it. */
interface Named {
  path: string;
  fileName: string;
}

/** The files of one copy: its parts, or itself. */
const copyFiles = (copy: LibVersion): Named[] => partsOf(copy)?.map((p) => ({ path: p.path, fileName: p.fileName })) ?? [{ path: copy.path, fileName: copy.fileName }];

/** One file as the dialog lists it: the copy it is of, and which of that copy's parts it is. */
interface Row {
  path: string;
  fileName: string;
  duration: number | null;
  size: number;
  missing: boolean;
  copy: LibVersion;
  /** From 1; nothing for a copy in one file. */
  part: number | null;
}

/** Every file of a film: each copy's parts together, in the order they play. */
function rowsOf(film: LibVideo): Row[] {
  return copiesOf(film).flatMap((copy): Row[] => {
    const parts = partsOf(copy);
    if (!parts) return [{ path: copy.path, fileName: copy.fileName, duration: copy.duration, size: copy.size, missing: copy.missing, copy, part: null }];
    return parts.map((p, i) => ({ path: p.path, fileName: p.fileName, duration: p.duration, size: p.size, missing: p.missing, copy, part: i + 1 }));
  });
}

/** A file of a film as the video What is this? is asked about: that file alone, not the film's other copies. */
const asFile = (film: LibVideo, file: Named): LibVideo => ({ ...film, path: file.path, fileName: file.fileName, versions: [], parts: undefined, marked: false });

/** One file: to pick, its copy to call as the person likes, and what else can be done with that copy. */
function FileRow({ row, picked, order, onPick, named, onName, menu }: {
  row: Row;
  picked: boolean;
  /** Its place among the files ticked, when several are: the order they would play in as parts. */
  order: number | null;
  onPick: (on: boolean) => void;
  named: boolean;
  onName: (text: string) => void;
  /** What can be done with its copy: with the copy's first file. */
  menu: MenuItem[];
}) {
  const { copy } = row;
  // A copy's name, its badge, its menu and its picture's facts are said once, with its first file.
  const first = row.part === null || row.part === 1;
  const [text, setText] = useState(copy.label ?? '');
  useEffect(() => setText(copy.label ?? ''), [copy.label]);
  const badge = first ? quality(copy) : null;
  const save = () => text.trim() !== (copy.label ?? '') && onName(text);
  return (
    <div role="listitem" className="mp-file">
      <Checkbox checked={picked} onChange={onPick} aria-label={strings.versions.pick(row.fileName)} />
      {order ? (
        <span className="mp-file-order" title={strings.versions.order(order, row.fileName)}>
          {order}
        </span>
      ) : undefined}
      <span className="mp-file-badge">{badge ? <MediaBadge title={badge.name}>{badge.short}</MediaBadge> : undefined}</span>
      <div className="mp-file-main">
        {named && first ? (
          <label className="mp-file-named">
            <span>{strings.versions.nameLabel}</span>
            <TextInput
              value={text}
              onChange={(e) => setText(e.target.value)}
              onBlur={save}
              onKeyDown={(e) => {
                if (e.key === 'Enter') save();
              }}
              placeholder={versionText(copy)}
              aria-label={strings.versions.nameOf(row.fileName)}
              maxLength={80}
            />
          </label>
        ) : undefined}
        <span className="mp-file-name" title={row.path}>
          {row.fileName}
        </span>
        <span className="mp-file-facts">
          {[
            row.part ? strings.versions.part(row.part) : '',
            row.duration ? formatDuration(row.duration) : '',
            row.size > 0 ? formatBytes(row.size) : '',
            first ? (copy.hdr ?? '') : '',
            row.missing ? strings.missing.short : '',
            first && copy.doubt ? strings.doubt.short : '',
          ].filter(Boolean).join(' · ')}
        </span>
      </div>
      {first ? <Menu align="end" ariaLabel={strings.versions.menuOf(row.fileName)} triggerSize="sm" items={menu} /> : undefined}
    </div>
  );
}

/** Where a copy goes: one of the library's other films (it becomes a version of it) or one of its series. */
function MoveForm({ from, onFilm, onSeries, onClose }: {
  from: LibVideo;
  onFilm: (film: LibVideo) => void;
  onSeries: (series: LibSeries) => void;
  onClose: () => void;
}) {
  const library = useLibrary(true);
  const [to, setTo] = useState<string | null>(null);
  const films = useMemo(() => (library?.movies ?? []).filter((m) => !isClip(m) && m.id !== from.id), [library, from.id]);
  const series = useMemo(() => (library?.series ?? []).filter((s) => s.key), [library]);
  const options = useMemo(
    () =>
      [
        ...films.map((m) => ({ value: `film:${m.id}`, label: videoName(m), meta: [strings.versions.film, m.year ? String(m.year) : ''].filter(Boolean).join(' · ') })),
        ...series.map((s) => ({ value: `series:${s.key}`, label: s.title || strings.videos.unknownSeries, meta: `${strings.versions.series} · ${strings.videos.episodes(s.episodes.length)}` })),
      ].sort((a, b) => a.label.localeCompare(b.label, undefined, { numeric: true })),
    [films, series],
  );
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const film = films.find((m) => `film:${m.id}` === to);
    const show = series.find((s) => `series:${s.key}` === to);
    if (film) onFilm(film);
    else if (show) onSeries(show);
  };
  return (
    <ModalForm onSubmit={submit}>
      <ListPickerPanel label={strings.versions.moveSearch} options={options} stateOf={(value) => value === to} onChange={(value, on) => setTo(on ? value : null)} autoFocus />
      <FormActions dirty={to !== null} onCancel={onClose} primaryLabel={strings.versions.moveGo} primaryDisabled={!to} />
    </ModalForm>
  );
}

/**
 * Files that are with a film by their names alone and much shorter than it: often episodes of a series named like
 * the film. Said on the film's page and over its files, with the three things to do about it.
 */
export function DoubtNote({ film }: { film: LibVideo }) {
  const notify = useNotify();
  const [marking, setMarking] = useState(false);
  const [busy, setBusy] = useState(false);
  const versions = film.versions;
  const files = useMemo(() => (versions ?? []).filter((v) => v.doubt).flatMap(copyFiles), [versions]);
  // The same list from one render to the next: What is this? keeps what was written beside each.
  const rest = useMemo(() => files.slice(1), [files]);
  if (files.length === 0) return null;
  const paths = files.map((f) => f.path);
  const sure = (versions ?? []).filter((v) => !v.doubt).flatMap(copyFiles).map((f) => f.path);
  const run = (work: Promise<void>, said: string) => {
    setBusy(true);
    void work.then(() => notify(said, 'success'), (e) => notify(strings.match.failed(String(e)), 'error')).finally(() => setBusy(false));
  };
  return (
    <>
      <Notice
        tone="warning"
        actions={
          <>
            <Button size="sm" disabled={busy} onClick={() => setMarking(true)}>
              {strings.doubt.episodes(files.length)}
            </Button>
            <Button size="sm" variant="tonal" disabled={busy} onClick={() => run(splitFiles(paths, false, ''), strings.doubt.apartDone(files.length))}>
              {strings.doubt.apart}
            </Button>
            {/* The person's word puts them with the film: with its other files, or with the first of them. */}
            <Button size="sm" variant="tonal" disabled={busy} onClick={() => run(joinFiles(sure.length > 0 ? sure : paths.slice(0, 1), paths), strings.doubt.kept(files.length))}>
              {strings.doubt.keep(files.length)}
            </Button>
          </>
        }
      >
        {strings.doubt.note(files.length)}
      </Notice>
      <MarkDialog video={marking ? asFile(film, files[0]) : null} others={rest} onClose={() => setMarking(false)} />
    </>
  );
}

/**
 * A title's files: what each version is called; a copy moved to another title, made an episode, made a title of its
 * own or removed from the library, from its own menu; several ticked files moved out together or said to be one
 * film in several parts; and another title's files put with it. Nothing here touches a file.
 *
 * With `series`, the title is an episode of it: its copies are the files of the series that say its season and
 * number. A copy is moved, said to be something else, listed on its own (and put back with the others) or removed.
 */
function Files({ film, series, onClose }: { film: LibVideo; series?: LibSeries; onClose: () => void }) {
  const notify = useNotify();
  const remove = useRemove();
  const library = useLibrary(true);
  // As the library has it now: a name that was just written is in it, and files that were just made parts.
  const show = series ? library?.series.find((s) => seriesKey(s) === seriesKey(series)) : undefined;
  const current = (series ? show?.episodes : library?.movies)?.find((m) => m.id === film.id || hasFile(m, { path: film.path })) ?? film;
  // The other entries of its series with its season and number: copies the person listed on their own.
  const apart = useMemo(() => {
    const same = (e: LibVideo) => (e.season ?? null) === (current.season ?? null) && e.episode === current.episode && (e.lastEpisode ?? null) === (current.lastEpisode ?? null);
    return show && current.episode != null ? show.episodes.filter((e) => e.id !== current.id && same(e)) : [];
  }, [show, current]);
  const copies = useMemo(() => copiesOf(current), [current]);
  const rows = useMemo(() => rowsOf(current), [current]);
  const [picked, setPicked] = useState<string[]>([]);
  const [name, setName] = useState('');
  const [how, setHow] = useState<'together' | 'each'>('together');
  const [query, setQuery] = useState('');
  const [busy, setBusy] = useState(false);
  // What could not be done, said above Done until the next try.
  const [problem, setProblem] = useState('');
  // What is asked about: files to say what they are (in a series already picked, or on Episode), and a copy to move.
  const [marking, setMarking] = useState<{ files: Named[]; series?: LibSeries; alone?: boolean } | null>(null);
  const [moving, setMoving] = useState<LibVersion | null>(null);
  // One file from its own menu: the rest of its folder is offered, as What is this? does. Several: the others of them.
  const withIt = useMemo(() => (marking?.alone ? undefined : marking?.files.slice(1)), [marking]);
  // In the order they were ticked: the order parts play in.
  const chosen = useMemo(() => picked.flatMap((p) => rows.filter((r) => r.path === p)), [picked, rows]);
  const all = chosen.length === rows.length;
  const someParts = chosen.some((r) => r.part !== null);

  const failed = (e: unknown) => setProblem(strings.match.failed(String(e)));
  /** `left`: how many of the title's files stay with it. With none, there is nothing more to show here. */
  const run = (work: Promise<void>, said: string, left = rows.length) => {
    setBusy(true);
    setProblem('');
    void work
      .then(() => {
        notify(said, 'success');
        setPicked([]);
        setName('');
        if (left < 1) onClose();
      }, failed)
      .finally(() => setBusy(false));
  };
  const paths = chosen.map((f) => f.path);
  const move = () => run(splitFiles(paths, how === 'together', chosen.length > 1 && how === 'each' ? '' : name), strings.versions.moved(chosen.length), rows.length - chosen.length);

  /** A copy of an episode becomes an entry of its own in the series, with the same number; the toast puts it back. */
  const listApart = (copy: LibVersion, own: string[]) => {
    setBusy(true);
    setProblem('');
    // The toast's Undo may be pressed after this dialog is gone: its failure is a toast too.
    const undo = () => void episodeApart(own, false).catch((e) => notify(strings.match.failed(String(e)), 'error'));
    void episodeApart(own, true)
      .then(() => {
        setPicked([]);
        notify(strings.versions.apartDone(copy.fileName), 'success', { action: { label: strings.removed.undo, onClick: undo } });
      }, failed)
      .finally(() => setBusy(false));
  };
  const menuOf = (copy: LibVersion): MenuItem[] => {
    const files = copyFiles(copy);
    const own = files.map((f) => f.path);
    const left = rows.length - files.length;
    return tidyMenuItems([
      { key: 'move', label: strings.versions.moveTo, icon: <IconShare size={16} />, disabled: busy, onSelect: () => setMoving(copy) },
      series
        ? { key: 'what', label: strings.versions.what, icon: <IconSettings size={16} />, disabled: busy, onSelect: () => setMarking({ files, series, alone: true }) }
        : { key: 'episode', label: strings.versions.episode, icon: <IconMonitor size={16} />, disabled: busy, onSelect: () => setMarking({ files, alone: true }) },
      // The only copy is a title of its own already.
      ...(copies.length > 1
        ? [
            series
              ? { key: 'own', label: strings.versions.apart, icon: <IconCopy size={16} />, disabled: busy, onSelect: () => listApart(copy, own) }
              : { key: 'own', label: strings.versions.own, icon: <IconCopy size={16} />, disabled: busy, onSelect: () => run(splitFiles(own, true, ''), strings.versions.moved(1), left) },
          ]
        : []),
      { key: 'line', divider: true },
      {
        key: 'remove',
        label: strings.versions.remove,
        icon: <IconTrash size={16} />,
        danger: true,
        disabled: busy,
        onSelect: () => {
          setBusy(true);
          void remove(own, copy.fileName)
            .then((done) => {
              setPicked([]);
              if (done && left < 1) onClose();
            })
            .finally(() => setBusy(false));
        },
      },
    ]);
  };
  const moved = moving ? copyFiles(moving) : [];

  const others = useMemo(() => {
    const match = matcher(query);
    return match ? firstFew((library?.movies ?? []).filter((m) => m.id !== current.id && !isClip(m) && match(`${videoName(m)} ${m.year ?? ''} ${m.fileName}`)), query, videoName, 8) : [];
  }, [library, query, current.id]);
  const art = usePosters(useMemo(() => others.map((m) => m.poster ?? m.backdrop ?? null), [others]), 'tile');
  const options = others.map((m, i): ComboboxOption => ({
    id: m.id,
    label: videoName(m),
    detail: [m.year ? String(m.year) : '', strings.versions.files(filesOf(m).length)].filter(Boolean).join(' · '),
    icon: <IconFileVideo size={16} />,
    picture: art[i] ?? null,
  }));
  const join = (option: ComboboxOption) => {
    const other = others.find((m) => m.id === option.id);
    setQuery('');
    if (other) run(joinFiles(rows.map((f) => f.path), filesOf(other).map((f) => f.path)), strings.versions.joined(videoName(other)));
  };

  return (
    <ModalForm as="div">
      <FormHint>{series ? (rows.length > 1 ? strings.versions.hintEpisode : strings.versions.hintEpisodeOne) : rows.length > 1 ? strings.versions.hint : strings.versions.hintOne}</FormHint>
      {series ? undefined : <DoubtNote film={current} />}
      {apart.length > 0 ? (
        <Notice
          tone="warning"
          icon={<IconCopy size={18} />}
          actions={
            <Button
              size="sm"
              disabled={busy}
              onClick={() => run(episodeApart([...rows.map((r) => r.path), ...apart.flatMap((e) => filesOf(e).map((f) => f.path))], false), strings.versions.rejoined)}
            >
              {strings.versions.rejoin}
            </Button>
          }
        >
          {strings.versions.others(apart.length)}
        </Notice>
      ) : undefined}
      <div role="list" aria-label={strings.versions.files(rows.length)} className="mp-files">
        {rows.map((r) => (
          <FileRow
            key={r.path}
            row={r}
            named={copies.length > 1}
            picked={picked.includes(r.path)}
            order={picked.length > 1 && picked.includes(r.path) ? picked.indexOf(r.path) + 1 : null}
            onPick={(on) => setPicked(on ? [...picked, r.path] : picked.filter((p) => p !== r.path))}
            onName={(text) => void labelVersion(r.copy.path, text).catch(failed)}
            menu={menuOf(r.copy)}
          />
        ))}
      </div>
      {series ? (
        // An episode's files are only ticked to say they are one copy in several parts.
        chosen.length > 1 || someParts ? (
          <section className="mp-files-move" aria-label={strings.versions.makePartsEpisode}>
            {chosen.length > 1 ? <FormHint>{strings.versions.partsHint}</FormHint> : undefined}
            <ActionRow>
              {someParts ? (
                <Button disabled={busy} onClick={() => run(partFiles(paths, false), strings.versions.undidParts)}>
                  {strings.versions.notParts}
                </Button>
              ) : undefined}
              {chosen.length > 1 ? (
                <Button disabled={busy} onClick={() => run(partFiles(paths, true), strings.versions.madePartsEpisode(chosen.length))}>
                  {strings.versions.makePartsEpisode}
                </Button>
              ) : undefined}
            </ActionRow>
          </section>
        ) : undefined
      ) : chosen.length > 0 ? (
        <section className="mp-files-move" aria-label={strings.versions.move(chosen.length)}>
          {all ? (
            <FormHint>{strings.versions.notAll}</FormHint>
          ) : (
            <>
              {chosen.length > 1 ? (
                <SegmentedControl
                  options={[
                    { value: 'together' as const, label: strings.versions.together },
                    { value: 'each' as const, label: strings.versions.each },
                  ]}
                  value={how}
                  onChange={setHow}
                  ariaLabel={strings.versions.move(chosen.length)}
                  surface={1}
                />
              ) : undefined}
              {chosen.length === 1 || how === 'together' ? (
                <Field label={strings.versions.name} labelHint={strings.mark.optional} hint={strings.versions.nameHint}>
                  <TextInput value={name} onChange={(e) => setName(e.target.value)} maxLength={200} />
                </Field>
              ) : undefined}
              <ActionRow>
                <Button disabled={busy} onClick={() => setMarking({ files: chosen })}>
                  {strings.versions.episodes}
                </Button>
                <Button variant="tonal" disabled={busy} onClick={move}>
                  {strings.versions.move(chosen.length)}
                </Button>
              </ActionRow>
            </>
          )}
          {chosen.length > 1 || someParts ? (
            <>
              {chosen.length > 1 ? <FormHint>{strings.versions.partsHint}</FormHint> : undefined}
              <ActionRow>
                {someParts ? (
                  <Button disabled={busy} onClick={() => run(partFiles(paths, false), strings.versions.undidParts)}>
                    {strings.versions.notParts}
                  </Button>
                ) : undefined}
                {chosen.length > 1 ? (
                  <Button disabled={busy} onClick={() => run(partFiles(paths, true), strings.versions.madeParts(chosen.length))}>
                    {strings.versions.makeParts}
                  </Button>
                ) : undefined}
              </ActionRow>
            </>
          ) : undefined}
        </section>
      ) : (
        <Field label={strings.versions.join} hint={strings.versions.joinHint}>
          <Combobox value={query} onChange={setQuery} suggestions={options} onPick={join} placeholder={strings.versions.joinSearch} variant="search" disabled={busy} />
        </Field>
      )}
      <Problem>{problem}</Problem>
      <ActionRow>
        <Button variant="primary" onClick={onClose}>
          {strings.organise.done}
        </Button>
      </ActionRow>
      <Modal isOpen={moving !== null} title={strings.versions.moveTitle} description={moving ? strings.versions.moveHint(moving.fileName) : undefined} onClose={() => setMoving(null)} wide>
        {moving ? (
          <MoveForm
            key={moving.path}
            from={current}
            onClose={() => setMoving(null)}
            onFilm={(to) => {
              setMoving(null);
              run(moveFiles(moved.map((f) => f.path), filesOf(to).map((f) => f.path)), strings.versions.movedTo(videoName(to)), rows.length - moved.length);
            }}
            onSeries={(series) => {
              setMoving(null);
              setMarking({ files: moved, series });
            }}
          />
        ) : undefined}
      </Modal>
      <MarkDialog
        video={marking ? asFile(film, marking.files[0]) : null}
        series={marking?.series}
        others={withIt}
        episode
        onClose={() => setMarking(null)}
        onDone={onClose}
      />
    </ModalForm>
  );
}

/** The files of a film, or (with `series`) of an episode of that series. */
export function VersionsDialog({ film, series, onClose }: { film: LibVideo | null; series?: LibSeries; onClose: () => void }) {
  return (
    <Modal isOpen={film !== null} title={strings.versions.title} onClose={onClose} wide>
      {film ? <Files key={film.id} film={film} series={series} onClose={onClose} /> : undefined}
    </Modal>
  );
}
