/** What of a picture must stay in view (faces), found once by the desktop app (focus.rs) and kept. */
import { useEffect, useState } from 'react';
import { isDesktop } from '@pastel-studio/desktop';

export interface Focus {
  x: number;
  y: number;
}

const known = new Map<string, Promise<Focus | undefined>>();
const found = new Map<string, Focus | undefined>();

function ask(hash: string): Promise<Focus | undefined> {
  if (!known.has(hash)) {
    known.set(
      hash,
      import('@tauri-apps/api/core')
        .then(({ invoke }) => invoke<Record<string, Focus>>('image_focus', { hashes: [hash] }))
        .then(
          (all) => {
            found.set(hash, all[hash]);
            return all[hash];
          },
          () => undefined,
        ),
    );
  }
  return known.get(hash)!;
}

/** For pictures shown large: nothing until it is known, and when there is nothing to tell. */
export function useFocuses(hashes: readonly (string | null | undefined)[]): (Focus | undefined)[] {
  const [, setTurn] = useState(0);
  const wanted = hashes.map((h) => h ?? '').join('|');
  useEffect(() => {
    if (!isDesktop()) return;
    let alive = true;
    for (const hash of wanted.split('|')) if (hash && !found.has(hash)) void ask(hash).then((f) => alive && f && setTurn((n) => n + 1));
    return () => {
      alive = false;
    };
  }, [wanted]);
  return hashes.map((h) => (h ? found.get(h) : undefined));
}
