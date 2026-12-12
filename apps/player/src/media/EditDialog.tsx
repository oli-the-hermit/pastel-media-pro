import { useEffect, useMemo, useState, type FormEvent } from 'react';
import { Button, Field, FieldLock, FormActions, FormRow, ListPickerPanel, Modal, ModalForm, Tabs, TextArea, TextInput } from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { Failed, Reading } from './States';
import { editGet, editSave, type EditChange, type EditState, type EditWhat } from './corrections';
import { FileInfo } from './DetailsDialog';
import type { LibSeries, LibVideo } from './library';
import { MarkForm, SeriesMarkForm } from './MarkDialog';
import { categoryName, isClip } from './streaming';
import { Problem } from './Problem';
import { FilesForm } from './VersionsDialog';

/** Edit details' tabs: what is shown of the title, what it is, its files, and what is read from its file. */
export type EditTab = 'details' | 'type' | 'files' | 'info';

/** A title to edit, with what it is called (shown under the dialog's name). */
export interface EditTarget extends EditWhat {
  name: string;
  /**
   * The file the title is (a film, a clip, an episode with its series): Type says what that file is and where it
   * belongs, and Files lists the files of `title` (the film or the episode whichever of its copies is shown; the
   * file itself when it is left out). A clip has no Files. File info is said of `video`, the copy that is shown.
   */
  file?: { video: LibVideo; series?: LibSeries; title?: LibVideo };
  /** A whole series: Type is said of all its episodes at once. */
  series?: LibSeries;
  /** The tab it opens on: Details, when it is left out. */
  tab?: EditTab;
}

/**
 * The tabs a title has (ux.md §6, revisions of 2026-12-11, afternoon, and 2026-12-12, night): the same for every
 * title of its kind. File info is read from the file by the desktop app, so a page in a browser has none.
 */
function tabsOf(target: EditTarget): EditTab[] {
  const { file, series } = target;
  return [
    'details',
    ...(file || series ? (['type'] as const) : []),
    ...(file && !isClip(file.title ?? file.video) ? (['files'] as const) : []),
    ...(file && isDesktop() ? (['info'] as const) : []),
  ];
}

/** A field as the form holds it. It is the person's own once it says something else than the automatic value. */
interface Held {
  value: string;
  own: boolean;
}

/** The fields in the order they are shown: a film's or a series', and an episode's. */
const TITLE_FIELDS = ['title', 'original_title', 'tagline', 'overview'];
const EPISODE_FIELDS = ['episode_name', 'episode_overview'];
/** Side by side, under the others. */
const PAIR = ['year', 'certification'];
const LONG = new Set(['overview', 'episode_overview']);
/** Left empty, these are the automatic value again: a title can't have no name. */
const NEVER_EMPTY = new Set(['title', 'year', 'episode_name']);
const HINT_MAX = 160;

const LOCK_WORDS = { editedByYou: strings.edit.own, useAutomatic: strings.edit.useAutomatic };
const isYear = (text: string) => /^(18[7-9]\d|19\d\d|20\d\d|2100)$/.test(text.trim());
const sameList = (a: string[], b: string[]) => a.length === b.length && [...a].sort().join('\n') === [...b].sort().join('\n');
/** What the automatic value is, said under a field that holds the person's own. */
const automaticHint = (text: string) => (text ? strings.edit.automatic(text.length > HINT_MAX ? `${text.slice(0, HINT_MAX).trimEnd()}…` : text) : strings.edit.automaticNone);

function EditForm({ target, onClose }: { target: EditTarget; onClose: () => void }) {
  const notify = useNotify();
  const [state, setState] = useState<EditState | 'failed' | null>(null);
  /** Counts the Try agains: each reads the title once more. */
  const [tries, setTries] = useState(0);
  const [held, setHeld] = useState<Record<string, Held>>({});
  const [picked, setPicked] = useState<{ value: string[]; own: boolean } | null>(null);
  const [busy, setBusy] = useState(false);
  // A save that failed, said above the buttons until the next try.
  const [problem, setProblem] = useState('');
  const { kind, key } = target;
  useEffect(() => {
    let alive = true;
    void editGet({ kind, key }).then(
      (s) => {
        if (!alive) return;
        setState(s);
        setHeld(Object.fromEntries(Object.entries(s.fields).map(([name, f]) => [name, { value: f.value, own: f.own }])));
        setPicked(s.categories ? { value: s.categories.value, own: s.categories.own } : null);
      },
      () => alive && setState('failed'),
    );
    return () => {
      alive = false;
    };
  }, [kind, key, tries]);

  const known = state !== null && state !== 'failed' ? state : null;
  // Only what changed is sent: every other field stays as it is, the person's own or not.
  const changes = useMemo((): EditChange[] => {
    if (!known) return [];
    const out: EditChange[] = [];
    for (const [field, was] of Object.entries(known.fields)) {
      const now = held[field];
      if (now && (now.own !== was.own || (now.own && now.value !== was.value))) out.push({ field, value: now.own ? now.value : null });
    }
    const was = known.categories;
    if (was && picked && (picked.own !== was.own || (picked.own && !sameList(picked.value, was.value)))) out.push({ field: 'categories', value: picked.own ? picked.value : null });
    return out;
  }, [known, held, picked]);

  if (state === null) return <Reading size="sm">{strings.edit.reading}</Reading>;
  if (!known) {
    const again = () => {
      setState(null);
      setTries((n) => n + 1);
    };
    return <Failed size="sm" onRetry={again}>{strings.edit.failed}</Failed>;
  }

  const type = (field: string, text: string) => {
    const automatic = known.fields[field]?.automatic ?? '';
    setHeld((h) => ({ ...h, [field]: { value: text, own: text !== automatic && !(NEVER_EMPTY.has(field) && !text.trim()) } }));
  };
  const reset = (field: string) => setHeld((h) => ({ ...h, [field]: { value: known.fields[field]?.automatic ?? '', own: false } }));
  const resetAll = () => {
    setHeld(Object.fromEntries(Object.entries(known.fields).map(([name, f]) => [name, { value: f.automatic, own: false }])));
    if (known.categories) setPicked({ value: known.categories.automatic, own: false });
  };
  const anyOwn = Object.values(held).some((h) => h.own) || !!picked?.own;
  const badYear = !!held.year?.own && !isYear(held.year.value);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (busy || badYear || changes.length === 0) return;
    setBusy(true);
    setProblem('');
    void editSave({ kind, key }, changes)
      .then(
        () => {
          notify(strings.edit.saved, 'success');
          onClose();
        },
        (x) => setProblem(strings.match.failed(String(x))),
      )
      .finally(() => setBusy(false));
  };

  const field = (name: string) => {
    const was = known.fields[name];
    const now = held[name];
    if (!was || !now) return null;
    const change = (e: { target: { value: string } }) => type(name, e.target.value);
    return (
      <Field
        key={name}
        label={(strings.edit.fields as Record<string, string>)[name] ?? name}
        hint={now.own ? automaticHint(was.automatic) : undefined}
        error={name === 'year' && badYear ? strings.edit.yearError : undefined}
        action={<FieldLock own={now.own} onReset={() => reset(name)} disabled={busy} labels={LOCK_WORDS} />}
      >
        {LONG.has(name) ? (
          <TextArea value={now.value} onChange={change} placeholder={was.automatic} rows={5} maxLength={4000} />
        ) : (
          <TextInput value={now.value} onChange={change} placeholder={was.automatic} maxLength={name === 'year' ? 4 : 300} inputMode={name === 'year' ? 'numeric' : undefined} />
        )}
      </Field>
    );
  };

  const categories = known.categories;
  const choices = (categories?.choices ?? []).map((value) => ({ value, label: categoryName(value) })).sort((a, b) => a.label.localeCompare(b.label));
  const toggle = (value: string, on: boolean) => {
    if (!picked || !categories) return;
    const next = on ? [...picked.value.filter((v) => v !== value), value] : picked.value.filter((v) => v !== value);
    setPicked({ value: next, own: !sameList(next, categories.automatic) });
  };

  return (
    <ModalForm onSubmit={submit}>
      {(kind === 'episode' ? EPISODE_FIELDS : TITLE_FIELDS).map(field)}
      {kind === 'episode' ? undefined : <FormRow>{PAIR.map(field)}</FormRow>}
      {categories && picked ? (
        <Field
          label={strings.edit.categories}
          group
          hint={picked.own ? automaticHint(categories.automatic.map(categoryName).join(', ')) : undefined}
          action={<FieldLock own={picked.own} onReset={() => setPicked({ value: categories.automatic, own: false })} disabled={busy} labels={LOCK_WORDS} />}
        >
          <ListPickerPanel label={strings.edit.categoriesSearch} options={choices} stateOf={(value) => picked.value.includes(value)} onChange={toggle} />
        </Field>
      ) : undefined}
      <Problem>{problem}</Problem>
      <FormActions
        dirty={changes.length > 0}
        onCancel={onClose}
        primaryLabel={strings.edit.save}
        primaryDisabled={busy || badYear || changes.length === 0}
        leading={
          anyOwn ? (
            <Button disabled={busy} onClick={resetAll}>
              {strings.edit.allAutomatic}
            </Button>
          ) : undefined
        }
      />
    </ModalForm>
  );
}

/**
 * Edit details: one dialog for everything about a title, the same for every title of its kind.
 *
 * - Details: what a film, a series or an episode is called and what is said of it, as the person wants it shown. A
 *   field they change is theirs from then on: nothing found online replaces it, and "Use automatic" lets go of it.
 *   It never changes what the title is taken for: that is Type, and Find online.
 * - Type: what the file is (a film, an episode, a clip or an extra) and where it belongs (`MarkForm`); on a series,
 *   what all its episodes are (`SeriesMarkForm`).
 * - Files: a film's or an episode's files (`FilesForm`). "Files…" in a title's menu opens the dialog here.
 * - File info: what is read from the file that is shown (`FileInfo`): its name, folder, size, picture and sound.
 *   "File info…" in a title's menu opens the dialog here.
 */
export function EditDialog({ target, onClose, onMarked }: {
  target: EditTarget | null;
  onClose: () => void;
  /** The file, or the series' episodes, were said to be something else in Type (the series they joined, if any). */
  onMarked?: (seriesKey: string | null) => void;
}) {
  // The tab chosen in this opening; each opening starts on the one it asks for (Details, when it asks for none).
  const [chosen, setChosen] = useState<EditTab | null>(null);
  const open = target !== null;
  useEffect(() => {
    if (!open) setChosen(null);
  }, [open]);
  const tabs = target ? tabsOf(target) : [];
  const wanted = chosen ?? target?.tab ?? 'details';
  const tab = tabs.includes(wanted) ? wanted : 'details';
  const body = () => {
    if (!target) return undefined;
    const { file, series } = target;
    const title = file?.title ?? file?.video;
    const details = <EditForm key={`${target.kind}:${target.key}`} target={target} onClose={onClose} />;
    if (tabs.length < 2) return details;
    return (
      // One height on every tab, so the tabs stay under the pointer when another is chosen: what a tab holds scrolls
      // inside it.
      <Tabs className="mp-edit-tabs" tabs={tabs.map((key) => ({ key, label: strings.edit.tabs[key] }))} value={tab} onChange={(key) => setChosen(key as EditTab)} ariaLabel={strings.edit.title}>
        <div className="mp-edit-pane">
          {tab === 'files' && title ? (
            <FilesForm key={title.id} film={title} series={file?.series} onClose={onClose} />
          ) : tab === 'type' && file ? (
            <MarkForm key={file.video.path} video={file.video} series={file.series} onClose={onClose} onDone={onMarked} />
          ) : tab === 'info' && file ? (
            <FileInfo key={file.video.path} video={file.video} />
          ) : tab === 'type' && series ? (
            <SeriesMarkForm key={series.key ?? series.title} series={series} onClose={onClose} onDone={onMarked} />
          ) : (
            details
          )}
        </div>
      </Tabs>
    );
  };
  return (
    <Modal isOpen={open} title={strings.edit.title} description={target?.name} onClose={onClose} wide>
      {body()}
    </Modal>
  );
}
