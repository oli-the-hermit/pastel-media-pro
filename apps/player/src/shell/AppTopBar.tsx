import type { ReactNode } from 'react';
import { IconButton, IconFullscreen, IconFullscreenExit, IconMiniPlayer, TopBar } from '@pastel-studio/react';
import { DesktopWindowControls, DRAG_REGION, isDesktop } from '@pastel-studio/desktop';
import { strings } from '../strings';
import { toggleBigPicture, useBigPicture } from './bigPicture';
import { useMiniWindow } from './useMiniWindow';

interface AppTopBarProps {
  title: string;
  /** The page puts its parts in the title's place (Streaming's sections): where they go, handed over once it is there. */
  partsRef?: (place: HTMLElement | null) => void;
  /** The bell with the notification center. */
  notifications: ReactNode;
}

/**
 * The page title and the global tools. On the desktop the bar is also the frameless window's
 * title bar. Streaming's sections stand where the title is (ux.md §6, 2026-12-20): the title is then only said.
 *
 * In Big Picture the window lies over the whole screen: it is not moved, has no buttons of its own (the button
 * that leaves Big Picture stands for them, and Back on a first page offers to close the app), and the mini player,
 * a window of its own that would lie under this one, is not offered.
 */
export function AppTopBar({ title, partsRef, notifications }: AppTopBarProps) {
  const desktop = isDesktop();
  const mini = useMiniWindow();
  const bigPicture = useBigPicture();
  return (
    <TopBar
      title={title}
      titleHidden={!!partsRef}
      status={partsRef ? <div ref={partsRef} className="mp-top-parts-place" /> : undefined}
      dragRegionProps={desktop && !bigPicture ? DRAG_REGION : undefined}
      tools={
        <>
          {desktop && (
            <IconButton
              label={bigPicture ? strings.bigPicture.leave : strings.bigPicture.enter}
              description={bigPicture ? undefined : strings.bigPicture.hint}
              shortcut="F11"
              pressed={bigPicture}
              onClick={() => void toggleBigPicture()}
            >
              {bigPicture ? <IconFullscreenExit size={19} /> : <IconFullscreen size={19} />}
            </IconButton>
          )}
          {mini.supported && !bigPicture && (
            <IconButton label={mini.open ? strings.topBar.closeMini : strings.topBar.openMini} pressed={mini.open} onClick={mini.toggle}>
              <IconMiniPlayer size={19} />
            </IconButton>
          )}
          {notifications}
        </>
      }
      windowControls={desktop && !bigPicture ? <DesktopWindowControls /> : undefined}
    />
  );
}
