import { IconButton, IconFullscreen, IconFullscreenExit, IconHelp, IconMiniPlayer, TopBar } from '@pastel-studio/react';
import { DesktopWindowControls, DRAG_REGION, isDesktop } from '@pastel-studio/desktop';
import { ImportIndicator } from '../media/import/ImportQueue';
import { strings } from '../strings';
import { toggleBigPicture, useBigPicture } from './bigPicture';
import { useMiniWindow } from './useMiniWindow';

interface AppTopBarProps {
  title: string;
  onOpenHelp: () => void;
}

/**
 * The page title and the global tools. On the desktop the bar is also the frameless window's
 * title bar. The status slot stays empty until something plays (the now-playing chip).
 *
 * In Big Picture the window lies over the whole screen: it is not moved, has no buttons of its own (the button
 * that leaves Big Picture stands for them, and Back on a first page offers to close the app), and the mini player,
 * a window of its own that would lie under this one, is not offered.
 */
export function AppTopBar({ title, onOpenHelp }: AppTopBarProps) {
  const desktop = isDesktop();
  const mini = useMiniWindow();
  const bigPicture = useBigPicture();
  return (
    <TopBar
      title={title}
      dragRegionProps={desktop && !bigPicture ? DRAG_REGION : undefined}
      tools={
        <>
          <ImportIndicator />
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
          <IconButton label={strings.topBar.help} aria-haspopup="dialog" onClick={onOpenHelp}>
            <IconHelp size={19} />
          </IconButton>
        </>
      }
      windowControls={desktop && !bigPicture ? <DesktopWindowControls /> : undefined}
    />
  );
}
