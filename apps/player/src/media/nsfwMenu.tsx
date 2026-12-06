import { IconEyeOff, type MenuItem } from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { isNsfw, markNsfw, nsfwHiddenNow, type NsfwTitle } from './privacy';

/**
 * A title's menu line that says whether it is NSFW: "Mark as NSFW", or "Not NSFW" on one that is (by the person's
 * word or by itself). The line is in every menu, so that it is there says nothing. A title that is marked while NSFW
 * titles are hidden is gone at once: the note says where it went.
 */
export function useNsfwItem(): (title: NsfwTitle, name: string) => MenuItem | false {
  const notify = useNotify();
  return (title, name) => {
    if (!isDesktop()) return false;
    const now = isNsfw(title);
    const toggle = async () => {
      try {
        await markNsfw([title], !now);
        const p = strings.privacy;
        notify(now ? p.unmarked(name) : (await nsfwHiddenNow()) ? p.markedHidden(name) : p.marked(name), 'info');
      } catch (e) {
        notify(strings.privacy.failed(String(e)), 'error');
      }
    };
    return { key: 'nsfw', label: now ? strings.privacy.unmarkNsfw : strings.privacy.markNsfw, icon: <IconEyeOff size={16} />, onSelect: () => void toggle() };
  };
}
