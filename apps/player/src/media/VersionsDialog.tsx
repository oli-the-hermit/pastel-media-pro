import { useEffect, useMemo, useState } from 'react';
import {
  Button, Checkbox, Combobox, Field, formatBytes, formatDuration, IconFileVideo, MediaBadge, Modal, SegmentedControl, TextInput, type ComboboxOption,
} from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { joinFiles, labelVersion, partFiles, splitFiles } from './corrections';
import { useLibrary, usePosters, type LibVersion, type LibVideo } from './library';
import { firstFew, matcher } from './listing';
import { MarkDialog } from './MarkDialog';
import { filesOf, hasFile, partsOf } from './parts';
import { quality, versionText } from './quality';
import { isClip, videoName } from './streaming';

/** A film's copies: its versions, or the only one it has. */
function copiesOf(film: LibVideo): LibVersion[] {
  if (film.versions?.length) return film.versions;
  const { id, path, fileName, width = null, height = null, size = 0, hdr, missing = false, parts } = film;
  return [{ id, path, fileName, duration: film.duration ?? null, width, height, size, hdr, missing, edition: null, parts }];
}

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

/** One file: to pick, and its copy to call as the person likes. */
function FileRow({ row, picked, order, onPick, named, onName }: {
  row: Row;
  picked: boolean;
  /** Its place among the files ticked, when several are: the order they would play in as parts. */
  order: number | null;
  onPick: (on: boolean) => void;
  named: boolean;
  onName: (text: string) => void;
}) {
  const { copy } = row;
  // A copy's name, its badge and its picture's facts are said once, with its first file.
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
          ].filter(Boolean).join(' · ')}
        </span>
      </div>
    </div>
  );
}

/**
 * A title's files: what each version is called; files that are not versions of it moved to a title of their own (or
 * made episodes of a series); files that are one film in several parts said to be so, or not; and another title's
 * files put with it. Nothing here touches a file.
 */
function Files({ film, onClose }: { film: LibVideo; onClose: () => void }) {
  const notify = useNotify();
  const library = useLibrary(true);
  // As the library has it now: a name that was just written is in it, and files that were just made parts.
  const current = library?.movies.find((m) => m.id === film.id || hasFile(m, { path: film.path })) ?? film;
  const copies = useMemo(() => copiesOf(current), [current]);
  const rows = useMemo(() => rowsOf(current), [current]);
  const [picked, setPicked] = useState<string[]>([]);
  const [name, setName] = useState('');
  const [how, setHow] = useState<'together' | 'each'>('together');
  const [query, setQuery] = useState('');
  const [busy, setBusy] = useState(false);
  const [episodes, setEpisodes] = useState(false);
  // In the order they were ticked: the order parts play in.
  const chosen = useMemo(() => picked.flatMap((p) => rows.filter((r) => r.path === p)), [picked, rows]);
  const first = chosen[0];
  const rest = useMemo(() => chosen.slice(1), [chosen]);
  const all = chosen.length === rows.length;
  const someParts = chosen.some((r) => r.part !== null);

  const failed = (e: unknown) => notify(strings.match.failed(String(e)), 'error');
  const run = (work: Promise<void>, said: string, close = false) => {
    setBusy(true);
    void work
      .then(() => {
        notify(said, 'success');
        setPicked([]);
        setName('');
        if (close) onClose();
      }, failed)
      .finally(() => setBusy(false));
  };
  const paths = chosen.map((f) => f.path);
  const move = () => run(splitFiles(paths, how === 'together', chosen.length > 1 && how === 'each' ? '' : name), strings.versions.moved(chosen.length), rows.length - chosen.length < 1);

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
    <div className="mp-form">
      <p className="mp-match-count">{rows.length > 1 ? strings.versions.hint : strings.versions.hintOne}</p>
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
          />
        ))}
      </div>
      {chosen.length > 0 ? (
        <section className="mp-files-move" aria-label={strings.versions.move(chosen.length)}>
          {all ? (
            <p className="mp-match-count">{strings.versions.notAll}</p>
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
              <div className="mp-files-actions">
                <Button disabled={busy} onClick={() => setEpisodes(true)}>
                  {strings.versions.episodes}
                </Button>
                <Button variant="primary" disabled={busy} onClick={move}>
                  {strings.versions.move(chosen.length)}
                </Button>
              </div>
            </>
          )}
          {chosen.length > 1 || someParts ? (
            <>
              {chosen.length > 1 ? <p className="mp-match-count">{strings.versions.partsHint}</p> : undefined}
              <div className="mp-files-actions">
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
              </div>
            </>
          ) : undefined}
        </section>
      ) : (
        <Field label={strings.versions.join} hint={strings.versions.joinHint}>
          <Combobox value={query} onChange={setQuery} suggestions={options} onPick={join} placeholder={strings.versions.joinSearch} variant="search" disabled={busy} />
        </Field>
      )}
      <div className="mp-match-foot">
        <span />
        <Button onClick={onClose}>{strings.details.close}</Button>
      </div>
      <MarkDialog
        video={episodes && first ? { ...film, path: first.path, fileName: first.fileName, versions: [], parts: undefined, marked: false } : null}
        others={rest}
        onClose={() => setEpisodes(false)}
        onDone={onClose}
      />
    </div>
  );
}

export function VersionsDialog({ film, onClose }: { film: LibVideo | null; onClose: () => void }) {
  return (
    <Modal isOpen={film !== null} title={strings.versions.title} onClose={onClose} wide>
      {film ? <Files key={film.id} film={film} onClose={onClose} /> : undefined}
    </Modal>
  );
}
