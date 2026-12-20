import { useCallback, useEffect, useState } from 'react';
import { Button, EmptyState, IconButton, IconClose, IconFile, IconFileVideo, IconFolder, IconFolderPlus, IconMusic, IconRefresh, IconSearch, IconWarning, ListRow, Switch } from '@pastel-studio/react';
import { updateSettings, useSettings } from '../settings';
import { useBigPicture } from '../shell/bigPicture';
import { useNotify } from '../shell/notify';
import { SettingsPart } from '../shell/SettingsPart';
import { strings } from '../strings';
import { isOver, pickFolderFor, places, relinkPlace, removePlace, rescan, useJobs, type Place } from './import/api';
import { useImportFlow, type AddPreset } from './import/ImportFlow';
import { canAddFolders } from './library';
import { RemovedFiles } from './removing';
import { Nothing } from './States';

/**
 * Add a folder and Add files, for a page's own kind of media. Beside a page's search they are two bare icon
 * buttons (`icons`), named by their tooltips: actions, not fields or choices, so they carry no shape of their own.
 * Elsewhere they are written out; `primary` is for an empty page, whose one thing to do they are.
 *
 * In Big Picture the icons beside a search are not shown: they open a window that would lie under it, and import
 * is the normal window's. An empty page keeps its buttons, which then say why nothing opens.
 */
export function AddButtons({ preset, primary = false, icons = false }: { preset: AddPreset; primary?: boolean; icons?: boolean }) {
  const flow = useImportFlow();
  const bigPicture = useBigPicture();
  if (!canAddFolders() || (icons && bigPicture)) return null;
  if (icons) {
    return (
      <div className="mp-add mp-add--icons">
        <IconButton label={strings.library.add} surface={0} onClick={() => flow.addFolder(preset)}>
          <IconFolderPlus size={20} />
        </IconButton>
        <IconButton label={strings.library.addFiles} surface={0} onClick={() => flow.addFiles(preset)}>
          <IconFile size={20} />
        </IconButton>
      </div>
    );
  }
  return (
    <div className="mp-add">
      <Button variant={primary ? 'primary' : 'tonal'} size={primary ? 'md' : 'sm'} icon={<IconFolderPlus />} onClick={() => flow.addFolder(preset)}>
        {strings.library.add}
      </Button>
      <Button variant="tonal" size={primary ? 'md' : 'sm'} icon={<IconFile />} onClick={() => flow.addFiles(preset)}>
        {strings.library.addFiles}
      </Button>
    </div>
  );
}

/** A media page with nothing to show yet: one thing to do (ux.md, "capture before organising"). */
export function NoFolders({ preset }: { preset: AddPreset }) {
  return (
    <Nothing size="page"
      icon={preset === 'music' ? <IconMusic /> : <IconFileVideo />}
      title={preset === 'music' ? strings.empty.music : strings.empty.videos}
      action={canAddFolders() ? <AddButtons preset={preset} primary /> : undefined}
    >
      {strings.library.noFolders}
      {canAddFolders() ? undefined : <span className="mp-empty-more">{strings.library.browserOnly}</span>}
    </Nothing>
  );
}

/** The places, read again whenever a job finishes (it may have added files, or a folder), or `changed` does; never before they are `needed`. */
export function usePlaces(needed = true, changed?: unknown): [Place[], () => void] {
  const [list, setList] = useState<Place[]>([]);
  const jobs = useJobs();
  const finished = jobs.filter(isOver).length;
  const reload = useCallback(() => void places().then(setList, () => {}), []);
  useEffect(() => {
    if (needed) reload();
  }, [reload, finished, needed, changed]);
  return [list, reload];
}

const folderName = (path: string) => path.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || path;

/**
 * Settings → Library: the folders the library reads (each with its files, its filters' name, Check for changes and
 * Remove), Add a folder and Add files, and whether the files found are shown before adding (ux.md §2b).
 */
export function LibraryFoldersSettings() {
  const settings = useSettings();
  const [list, reload] = usePlaces();
  const showToast = useNotify();
  const failed = (e: unknown) => showToast(strings.library.failed(String(e)), 'error');
  if (!canAddFolders()) return <EmptyState>{strings.library.browserOnly}</EmptyState>;
  return (
    <SettingsPart title={strings.library.foldersLabel} note={strings.library.foldersHint}>
      {list.length === 0 ? undefined : (
        <div role="list" className="mp-rows">
          {list.map((p) => (
            <ListRow
              key={p.id}
              as="div"
              role="listitem"
              icon={p.found ? <IconFolder size={18} /> : <IconWarning size={18} />}
              title={p.path}
              description={strings.library.folderFacts(p.files, p.missing, strings.library.presets[p.preset] ?? p.preset)}
              actions={
                <>
                  {p.found ? undefined : (
                    <IconButton
                      label={strings.missing.findFolder(folderName(p.path))}
                      onClick={() =>
                        void pickFolderFor(strings.missing.findFolderTitle(folderName(p.path)))
                          .then((folder) => {
                            if (!folder) return;
                            return relinkPlace(p.id, folder).then(() => {
                              reload();
                              showToast(strings.missing.folderFound(folderName(folder)), 'success');
                            });
                          })
                          .catch(failed)
                      }
                    >
                      <IconSearch size={16} />
                    </IconButton>
                  )}
                  <IconButton label={strings.library.rescan(folderName(p.path))} disabled={!p.found} onClick={() => void rescan(p.id).catch(failed)}>
                    <IconRefresh size={16} />
                  </IconButton>
                  <IconButton
                    label={strings.library.remove(p.path)}
                    onClick={() =>
                      void removePlace(p.id).then(() => {
                        reload();
                        showToast(strings.library.removed(folderName(p.path)), 'info');
                      }, failed)
                    }
                  >
                    <IconClose size={16} />
                  </IconButton>
                </>
              }
            >
              {p.found ? undefined : <span className="mp-row-warning">{strings.library.gone}</span>}
            </ListRow>
          ))}
        </div>
      )}
      <div className="mp-add">
        <AddButtons preset="everything" />
        {list.length > 1 ? (
          <Button variant="tonal" size="sm" icon={<IconRefresh />} onClick={() => void rescan(null).catch(failed)}>
            {strings.library.rescanAll}
          </Button>
        ) : undefined}
      </div>
      <Switch label={strings.library.showReview} hint={strings.library.showReviewHint} checked={settings.showReview} onChange={(showReview) => updateSettings({ showReview })} />
      <RemovedFiles />
    </SettingsPart>
  );
}
