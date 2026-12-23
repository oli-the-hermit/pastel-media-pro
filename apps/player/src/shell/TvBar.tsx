import type { ReactNode } from 'react';
import { IconBack, IconButton, IconFullscreenExit, IconHelp, SectionBar } from '@pastel-studio/react';
import { strings } from '../strings';
import { leaveBigPicture } from './bigPicture';
import { pageBack } from './pageKeys';
import { pageLabel, type Page, type PageKey } from './pages';

interface TvBarProps {
  pages: Page[];
  page: PageKey;
  onSelect: (key: PageKey) => void;
  /** Back on a page with nothing to go back to: Big Picture's menu (leave it, close the app). */
  onRootBack: () => boolean;
  onOpenHelp: () => void;
  /** The bell with the notification center. */
  notifications?: ReactNode;
}

/**
 * Big Picture's bar across the top, in place of the menu at the side and the title bar (Plan 8, Round N): the
 * sections, which the arrows of a remote reach from the top of every page, with Back before them and the notifications,
 * Help and the way out of Big Picture after them.
 *
 * Back is here on every page because a TV remote has no key for it that reaches the app (its own Back leaves the
 * stream): it does what Esc does, the page's own Back button when it has one, else the menu that leaves Big
 * Picture or closes the app. The profile menu and Settings stay in the normal window.
 */
export function TvBar({ pages, page, onSelect, onRootBack, onOpenHelp, notifications }: TvBarProps) {
  return (
    <SectionBar
      label={strings.nav.label}
      items={pages.map(({ key, icon }) => ({ key, label: pageLabel(key), icon }))}
      activeKey={page}
      onSelect={(key) => onSelect(key as PageKey)}
      start={
        <IconButton label={strings.bigPicture.back} shortcut="Esc" onClick={() => void pageBack(onRootBack)}>
          <IconBack size={21} />
        </IconButton>
      }
      end={
        <>
          {notifications}
          <IconButton label={strings.topBar.help} aria-haspopup="dialog" onClick={onOpenHelp}>
            <IconHelp size={21} />
          </IconButton>
          <IconButton label={strings.bigPicture.leave} shortcut="F11" onClick={() => void leaveBigPicture()}>
            <IconFullscreenExit size={21} />
          </IconButton>
        </>
      }
    />
  );
}
