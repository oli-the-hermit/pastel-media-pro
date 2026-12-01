import { useEffect, useMemo, useState } from 'react';
import {
  Button, Checkbox, Combobox, Field, formatBytes, formatDuration, IconFileVideo, MediaBadge, Modal, SegmentedControl, TextInput, type ComboboxOption,
} from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { joinFiles, labelVersion, splitFiles } from './corrections';
import { useLibrary, usePosters, type LibVersion, type LibVideo } from './library';
import { firstFew, matcher } from './listing';
import { MarkDialog } from './MarkDialog';
import { quality, versionText } from './quality';
import { isClip, videoName } from './streaming';

/** A film's files: its versions, or the only one it has. */
function filesOf(film: LibVideo): LibVersion[] {
  if (film.versions?.length) return film.versions;
  const { id, path, fileName, width = null, height = null, size = 0, hdr, missing = false } = film;
  return [{ id, path, fileName, duration: film.duration ?? null, width, height, size, hdr, missing, edition: null }];
}

/** One file: to pick, and to call as the person likes. */
function FileRow({ file, picked, onPick, named, onName }: { file: LibVersion; picked: boolean; onPick: (on: boolean) => void; named: boolean; onName: (text: string) => void }) {
  const [text, setText] = useState(file.label ?? '');
  useEffect(() => setText(file.label ?? ''), [file.label]);
  const badge = quality(file);
  const save = () => text.trim() !== (file.label ?? '') && onName(text);
  return (
    <div role="listitem" className="mp-file">
      <Checkbox checked={picked} onChange={onPick} aria-label={strings.versions.pick(file.fileName)} />
      <span className="mp-file-badge">{badge ? <MediaBadge title={badge.name}>{badge.short}</MediaBadge> : undefined}</span>
      <div className="mp-file-main">
        {named ? (
          <TextInput
            value={text}
            onChange={(e) => setText(e.target.value)}
            onBlur={save}
            onKeyDown={(e) => {
              if (e.key === 'Enter') save();
            }}
            placeholder={versionText(file)}
            aria-label={strings.versions.nameOf(file.fileName)}
            maxLength={80}
          />
        ) : undefined}
        <span className="mp-file-name" title={file.path}>
          {file.fileName}
        </span>
        <span className="mp-file-facts">
          {[file.duration ? formatDuration(file.duration) : '', file.size > 0 ? formatBytes(file.size) : '', file.hdr ?? '', file.missing ? strings.missing.short : ''].filter(Boolean).join(' · ')}
        </span>
      </div>
    </div>
  );
}

/**
 * A title's files: what each version is called; files that are not versions of it moved to a title of their own (or
 * made episodes of a series); and another title's files put with it. Nothing here touches a file.
 */
function Files({ film, onClose }: { film: LibVideo; onClose: () => void }) {
  const notify = useNotify();
  const library = useLibrary(true);
  // As the library has it now: a name that was just written is in it.
  const current = library?.movies.find((m) => m.id === film.id || m.versions?.some((v) => v.path === film.path)) ?? film;
  const files = useMemo(() => filesOf(current), [current]);
  const [picked, setPicked] = useState<string[]>([]);
  const [name, setName] = useState('');
  const [how, setHow] = useState<'together' | 'each'>('together');
  const [query, setQuery] = useState('');
  const [busy, setBusy] = useState(false);
  const [episodes, setEpisodes] = useState(false);
  const chosen = files.filter((f) => picked.includes(f.path));
  const first = files.find((f) => f.path === picked[0]);
  const all = chosen.length === files.length;
  const rest = useMemo(() => files.filter((f) => picked.slice(1).includes(f.path)), [files, picked]);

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
  const move = () => run(splitFiles(chosen.map((f) => f.path), how === 'together', chosen.length > 1 && how === 'each' ? '' : name), strings.versions.moved(chosen.length), files.length - chosen.length < 1);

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
    if (other) run(joinFiles(files.map((f) => f.path), filesOf(other).map((f) => f.path)), strings.versions.joined(videoName(other)));
  };

  return (
    <div className="mp-form">
      <p className="mp-match-count">{files.length > 1 ? strings.versions.hint : strings.versions.hintOne}</p>
      <div role="list" aria-label={strings.versions.files(files.length)} className="mp-files">
        {files.map((f) => (
          <FileRow
            key={f.path}
            file={f}
            named={files.length > 1}
            picked={picked.includes(f.path)}
            onPick={(on) => setPicked(on ? [...picked, f.path] : picked.filter((p) => p !== f.path))}
            onName={(text) => void labelVersion(f.path, text).catch(failed)}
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
        video={episodes && first ? { ...film, path: first.path, fileName: first.fileName, versions: [], marked: false } : null}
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
