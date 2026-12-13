import { useEffect, useState } from 'react';
import { Button, Field, IconTrash, Select, formatBytes } from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { useNotify } from '../shell/notify';
import { SettingsPart } from '../shell/SettingsPart';
import { strings } from '../strings';
import { coversCleared } from './library';

/** What the desktop app says of its image cache (Rust `CacheInfo`). */
interface CacheInfo {
  bytes: number;
  pictures: number;
  capMb: number;
}

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

const CAPS = [500, 1024, 2048, 4096, 8192];

/**
 * Settings → Library, under the folders: the pictures the app keeps (frames taken from your videos, art found beside them or online),
 * how much room they may take, and Clear cache at the end of the part's heading. Everything dropped can be made again; your own
 * files are never touched.
 */
export function StorageSettings() {
  const notify = useNotify();
  const [info, setInfo] = useState<CacheInfo | null>(null);
  const failed = (e: unknown) => notify(strings.storage.failed(String(e)), 'error');
  useEffect(() => {
    if (!isDesktop()) return;
    let alive = true;
    void invoke<CacheInfo>('cache_info').then(
      (i) => alive && setInfo(i),
      () => {},
    );
    return () => {
      alive = false;
    };
  }, []);
  // In a browser the folders' own note says the desktop app is needed.
  if (!isDesktop()) return null;
  const caps = info && !CAPS.includes(info.capMb) ? [...CAPS, info.capMb].sort((a, b) => a - b) : CAPS;
  return (
    <SettingsPart
      title={strings.storage.picturesLabel}
      note={strings.storage.picturesHint}
      action={
        <Button
          variant="tonal"
          size="sm"
          icon={<IconTrash />}
          disabled={!info || info.pictures === 0}
          onClick={() =>
            void invoke<CacheInfo>('cache_clear').then((now) => {
              setInfo(now);
              // A cover found online went with the rest: the albums on screen ask for theirs again.
              coversCleared();
              notify(strings.storage.cleared, 'success');
            }, failed)
          }
        >
          {strings.storage.clear}
        </Button>
      }
    >
      <p className="mp-settings-value">{info ? strings.storage.use(formatBytes(info.bytes), info.pictures) : strings.storage.reading}</p>
      <Field label={strings.storage.capLabel} hint={strings.storage.capHint} htmlFor="mp-cache-cap">
        <Select
          id="mp-cache-cap"
          value={info?.capMb ?? 4096}
          options={caps.map((mb) => ({ value: mb, label: formatBytes(mb * 1024 * 1024) }))}
          onChange={(mb) => void invoke<CacheInfo>('cache_set_cap', { mb }).then(setInfo, failed)}
        />
      </Field>
    </SettingsPart>
  );
}
