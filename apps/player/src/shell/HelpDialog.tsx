import { useEffect, useState } from 'react';
import { IconBook, IconChevronLeft, IconInfo, IconKeyboard, ListRow, Modal, ShortcutList, TextButton, type ShortcutGroup } from '@pastel-studio/react';
import { version } from '../../package.json';
import { strings } from '../strings';
import { AboutView } from './AboutView';

type HelpPage = 'home' | 'start' | 'shortcuts' | 'about';

const h = strings.help;
const group = (title: string, keys: readonly (readonly [string, string])[]): ShortcutGroup => ({ title, shortcuts: keys.map(([key, label]) => ({ keys: key, label })) });
/** Groups side by side on the wide page: while something plays, on every page, with a controller; then the upright videos' feed. */
const KEYS = [group(h.keysHint, h.keys), group(h.pageKeysHint, h.pageKeys), group(h.padTitle, h.pad), group(h.feedKeysHint, h.feedKeys)];

/**
 * Help, as Pastel Studio Pro has it: a short list of places to go, each with its page and a way back (ux.md §6).
 * Getting started, the keys and the controller on a wide page, and About.
 */
export function HelpDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [page, setPage] = useState<HelpPage>('home');
  // Each opening starts at the list.
  useEffect(() => {
    if (open) setPage('home');
  }, [open]);

  const titles: Record<HelpPage, string> = { home: h.title, start: h.startTitle, shortcuts: h.keysTitle, about: h.aboutTitle };

  return (
    <Modal isOpen={open} title={titles[page]} size={page === 'shortcuts' ? 'xl' : page === 'about' ? 'lg' : 'md'} onClose={onClose} dismissible>
      {page === 'home' ? undefined : (
        <TextButton className="mp-help-back" onClick={() => setPage('home')}>
          <IconChevronLeft size={16} />
          {h.back}
        </TextButton>
      )}
      {page === 'home' ? (
        <div className="mp-help-list">
          <ListRow icon={<IconBook size={20} />} title={h.startTitle} description={h.startDescription} onClick={() => setPage('start')} />
          <ListRow icon={<IconKeyboard size={20} />} title={h.keysTitle} description={h.keysDescription} onClick={() => setPage('shortcuts')} />
          <ListRow icon={<IconInfo size={20} />} title={h.aboutTitle} description={strings.about.version(version)} onClick={() => setPage('about')} />
          <p className="mp-note">
            {h.issuesTitle} {h.issues}
          </p>
        </div>
      ) : page === 'start' ? (
        <div className="mp-help-text">
          <section aria-labelledby="mp-help-play">
            <h3 id="mp-help-play">{h.playTitle}</h3>
            <p>{h.play}</p>
          </section>
          <section aria-labelledby="mp-help-library">
            <h3 id="mp-help-library">{h.libraryTitle}</h3>
            <p>{h.library}</p>
          </section>
        </div>
      ) : page === 'shortcuts' ? (
        <div className="mp-help-text">
          <ShortcutList groups={KEYS} />
          <p>{h.padHint}</p>
        </div>
      ) : (
        <AboutView />
      )}
    </Modal>
  );
}
