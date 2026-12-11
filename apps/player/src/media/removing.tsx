import { useCallback, useEffect, useState } from 'react';
import { Button, ConfirmModal, Field, IconButton, IconFileAudio, IconFileVideo, IconUndo, Modal } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { folderOf, removedFiles, removeFiles, restoreFiles, type Removed } from './corrections';
import { useLibraryChanges } from './library';

/**
 * Remove from the library: the app forgets files and never touches them. The toast that says so undoes it; what
 * was removed stays listed in Settings, to bring back.
 */
export function useRemove() {
  const notify = useNotify();
  return useCallback(
    (paths: string[], name: string): Promise<boolean> => {
      const failed = (e: unknown) => notify(strings.match.failed(String(e)), 'error');
      const undo = () => void restoreFiles(paths).then((n) => notify(strings.removed.back(n), 'success'), failed);
      return removeFiles(paths).then(
        () => {
          notify(strings.removed.done(name), 'success', { action: { label: strings.removed.undo, onClick: undo } });
          return true;
        },
        (e) => {
          failed(e);
          return false;
        },
      );
    },
    [notify],
  );
}

/** A whole title leaves the library: asked first, since it is every file of it. */
export function RemoveTitle({ title, onClose }: { title: { name: string; paths: string[] } | null; onClose: () => void }) {
  const remove = useRemove();
  return (
    <Modal isOpen={title !== null} title={strings.removed.menu} onClose={onClose} dismissible>
      {title ? (
        <ConfirmModal
          message={`${strings.removed.ask(title.name)} ${strings.removed.askHint(title.paths.length)}`}
          confirmLabel={strings.removed.confirm}
          onConfirm={() => void remove(title.paths, title.name)}
          onClose={onClose}
        />
      ) : undefined}
    </Modal>
  );
}

const day = (seconds: number) => new Date(seconds * 1000).toLocaleDateString();
/** A file's folder as a person writes it: without the prefix Windows puts before a long path. */
const shownFolder = (path: string) => folderOf(path).replace(/^\\\\\?\\/, '');

/** Settings → Library: the files that were removed, each to bring back. */
export function RemovedFiles() {
  const notify = useNotify();
  // Read again whenever the library changes: a file removed or brought back anywhere in the window.
  const changes = useLibraryChanges();
  const [list, setList] = useState<Removed[]>([]);
  useEffect(() => {
    let alive = true;
    void removedFiles().then((all) => alive && setList(all), () => {});
    return () => {
      alive = false;
    };
  }, [changes]);
  const back = (paths: string[]) =>
    void restoreFiles(paths).then(
      (n) => {
        setList((all) => all.filter((r) => !paths.includes(r.path)));
        notify(strings.removed.back(n), 'success');
      },
      (e) => notify(strings.match.failed(String(e)), 'error'),
    );
  return (
    <Field label={strings.removed.label} hint={list.length === 0 ? strings.removed.none : strings.removed.hint} group>
      {/* `undefined`, never `false`: the design system's Field counts `false` as a child and crashes on it. */}
      {list.length === 0 ? undefined : (
        <ul className="mp-folders mp-removed">
          {list.map((r) => (
            <li key={r.path} className={r.missing ? 'is-gone' : undefined}>
              {r.kind === 'audio' ? <IconFileAudio size={18} /> : <IconFileVideo size={18} />}
              <span className="mp-folder-text">
                <span className="mp-folder-path">{r.fileName}</span>
                <span className="mp-folder-facts">{[shownFolder(r.path), strings.removed.when(day(r.removedAt)), r.missing ? strings.removed.gone : ''].filter(Boolean).join(' · ')}</span>
              </span>
              <IconButton label={strings.removed.bringBack(r.fileName)} onClick={() => back([r.path])}>
                <IconUndo size={16} />
              </IconButton>
            </li>
          ))}
        </ul>
      )}
      {list.length > 1 ? (
        <div className="mp-add">
          <Button variant="tonal" size="sm" icon={<IconUndo />} onClick={() => back(list.map((r) => r.path))}>
            {strings.removed.bringAll}
          </Button>
        </div>
      ) : undefined}
    </Field>
  );
}
