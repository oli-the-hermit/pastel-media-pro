import { useCallback, useEffect, useRef, useState } from 'react';
import {
  AccountMenu, AppShell, AppShellPage, EmptyState, IconLogOut, IconPlay, NavRail, NowPlayingBar, ToastRegion, useDrawer, useSpatialFocus, useToasts,
} from '@pastel-studio/react';
import { ImportProvider } from './media/import/ImportFlow';
import { NoFolders } from './media/LibraryFolders';
import { FormatsPage, useFormatsAddress } from './host/FormatsPage';
import { HostGate, useSignOut } from './host/HostGate';
import { isWebHost } from './host/host';
import { isEmptyLibrary, useLibrary, type Library } from './media/library';
import { pickFiles, useOpenedFiles } from './media/opened';
import { PlaybackProvider, usePlayback } from './media/playback';
import { OrganiseDialogs } from './media/OrganiseDialogs';
import { Reading } from './media/States';
import { TileMenuProvider } from './media/TileQuick';
import { PlayerPage, useNowPlayingTrack } from './media/PlayerPage';
import { MissingDialogs } from './media/missing';
import { PlaylistDialogs } from './media/PlaylistActions';
import { MusicPage, useLikes } from './media/MusicPage';
import { WatchlistDialogs } from './media/WatchlistActions';
import { LibraryPage } from './media/LibraryPage';
import { StreamingPage } from './media/StreamingPage';
import { rememberLastPage, useSettings } from './settings';
import { accountViews, HELP } from './shell/accountViews';
import { AppTopBar } from './shell/AppTopBar';
import { useBigPictureDialogs } from './shell/BigPictureDialogs';
import { useBigPictureWindow } from './shell/bigPicture';
import { useTileSize } from './media/TileSizeSlider';
import { HelpDialog } from './shell/HelpDialog';
import { TvBar } from './shell/TvBar';
import { TvKeyboard } from './shell/TvKeyboard';
import { Notifications } from './shell/Notifications';
import { NotifyContext } from './shell/notify';
import { usePadInput } from './shell/input';
import { usePageKeys } from './shell/pageKeys';
import { pageLabel, startPage, visiblePages, type PageKey } from './shell/pages';
import type { SettingsTab } from './shell/SettingsView';
import { usePlayerShortcuts } from './shell/shortcuts';
import { useSongBar } from './shell/songBar';
import { TopBarPlace } from './shell/topBarParts';
import { strings } from './strings';
import { useAppearance } from './theme';

// A placeholder mark until the logo is designed.
const BRAND = { mark: <IconPlay size={16} />, name: strings.app.name };
const PROFILE = { name: strings.account.defaultName };

interface PageContentProps {
  page: PageKey;
  library: Library | null;
  onOpenFiles: () => void;
  onLeaveVideo: () => void;
}

function PageContent({ page, library, onOpenFiles, onLeaveVideo }: PageContentProps) {
  if (page === 'player') return <PlayerPage library={library} onOpenFiles={onOpenFiles} onLeaveVideo={onLeaveVideo} />;
  // Nothing to read yet: the media pages ask for one folder (ux.md, "capture before organising").
  if ((page === 'music' || page === 'streaming') && library && isEmptyLibrary(library)) return <NoFolders preset={page === 'music' ? 'music' : 'movies'} />;
  if (page === 'streaming') return <StreamingPage library={library} />;
  if (page === 'music') return library ? <MusicPage library={library} /> : <Reading size="page">{strings.library.reading}</Reading>;
  if (page === 'playlists') return library ? <LibraryPage library={library} /> : <Reading size="page">{strings.library.reading}</Reading>;
  return <EmptyState>{strings.pages[page].empty}</EmptyState>;
}

/** The bar along the bottom with the song that is loaded, where `useSongBar` gives it a place. */
function NowPlaying({ library }: { library: Library | null }) {
  const playback = usePlayback();
  const track = useNowPlayingTrack(library);
  const { liked, like } = useLikes();
  const { current } = playback;
  return (
    <NowPlayingBar
      liked={!!current && liked.has(current.id)}
      onLikedChange={current?.addedAt ? (on) => like(current.id, on) : undefined}
      media={playback.engine}
      track={track}
      onPrevious={playback.previous}
      onNext={playback.next}
      hasPrevious={playback.index > 0}
      hasNext={playback.index < playback.queue.length - 1}
    />
  );
}

function Main({ launchedWithFiles }: { launchedWithFiles: boolean }) {
  const settings = useSettings();
  const [page, setPage] = useState<PageKey>(() => startPage(settings, launchedWithFiles));
  const [helpOpen, setHelpOpen] = useState(false);
  // The profile menu's view that is open, and the tab Settings starts on.
  const [view, setView] = useState<{ key: string | null; tab?: SettingsTab }>({ key: null });
  const [topBarPlace, setTopBarPlace] = useState<HTMLElement | null>(null);
  const drawer = useDrawer('pastelmedia_drawer');
  const appearance = useAppearance();
  const { toasts, showToast, dismissToast } = useToasts();
  const playback = usePlayback();
  const pages = visiblePages(settings);
  const songBar = useSongBar(page, playback.engine.playing);
  // Read the first time a page that shows it opens; never at launch (D16), never for a hidden Streaming tab.
  const library = useLibrary(page === 'music' || page === 'playlists' || (page === 'streaming' && settings.showStreaming));
  // In a browser behind a log-in the menu's last entry leaves the session; profiles are not there yet.
  const signOut = useSignOut();
  const exit = signOut
    ? { label: strings.signIn.signOut, icon: <IconLogOut />, onSelect: async () => void ((await signOut()) || showToast(strings.signIn.signOutFailed, 'error')) }
    : { label: strings.account.switchProfile, icon: <IconLogOut />, onSelect: () => showToast(strings.account.switchProfileLater, 'info') };

  const go = useCallback((key: PageKey) => {
    setPage(key);
    rememberLastPage(key);
  }, []);

  // Streaming switched off while open: back to the player.
  useEffect(() => {
    if (!pages.some((p) => p.key === page)) go('player');
  }, [pages, page, go]);

  usePlayerShortcuts(playback);
  // Big Picture: the window over the whole screen (F11, the top bar, a launch or the setting that asks for it), the
  // menu that leaves it, and the offer when a controller wakes.
  const tv = useBigPictureWindow();
  useTileSize();
  const bigPicture = useBigPictureDialogs(showToast);
  // Esc and Backspace go back, "/" searches; the arrow keys go from one row, grid or button of a page to the next
  // (ux.md §6). Never on the player: its keys are the video's. With nothing to go back to, Big Picture's menu.
  usePageKeys(bigPicture.rootBack);
  const arrows = useSpatialFocus({ disabled: tv });
  // In Big Picture the arrows are all a remote has: they walk the whole window, from the top of a page up to the
  // bar with Back and the sections, from its bottom down to what plays. A video keeps them (`VideoView`).
  const watching = playback.video != null && page === 'player';
  const windowArrows = useSpatialFocus({ disabled: !tv || watching });

  const { error, clearError, skipped, clearSkipped, playOpened, joinOpened } = playback;
  useEffect(() => {
    if (!skipped) return;
    showToast(strings.playback.skipped(skipped.split(/[\\/]/).pop() ?? skipped), 'error');
    clearSkipped();
  }, [skipped, clearSkipped, showToast]);
  useEffect(() => {
    if (!error) return;
    const words: Record<string, string> = { unplayable: strings.playback.unplayable, browser: strings.playback.browser };
    showToast(words[error] ?? strings.playback.failed(error), 'error');
    clearError();
  }, [error, clearError, showToast]);

  // Files from the system play at once, on the player (D16).
  useOpenedFiles(
    useCallback(
      (items, joins) => {
        if (joins) joinOpened(items);
        else playOpened(items);
        go('player');
      },
      [playOpened, joinOpened, go],
    ),
  );
  const openFiles = useCallback(() => {
    void pickFiles().then(
      (items) => items.length > 0 && playOpened(items),
      (e) => showToast(strings.playback.failed(String(e)), 'error'),
    );
  }, [playOpened, showToast]);

  // A video picked on any page plays on the player. The page it was picked on is kept, with whatever it had open
  // (a film's or a series' title page): the player's Back button returns there.
  const video = playback.video != null;
  const cameFrom = useRef<PageKey | null>(null);
  // What had the focus when the video started (a Play button, a tile): it gets it back with the page.
  const playedFrom = useRef<HTMLElement | null>(null);
  useEffect(() => {
    if (!video) {
      cameFrom.current = null;
      return;
    }
    const focused = document.activeElement;
    playedFrom.current = focused instanceof HTMLElement && focused !== document.body && !focused.closest('[role="dialog"], [role="menu"]') ? focused : null;
    setPage((p) => {
      if (p !== 'player') cameFrom.current = p;
      return 'player';
    });
  }, [video]);
  const { stop } = playback;
  const leaveVideo = useCallback(() => {
    const back = cameFrom.current;
    cameFrom.current = null;
    stop();
    if (!back || !pages.some((p) => p.key === back)) return;
    go(back);
    // The keyboard goes on where it was: on what started the video, else on the page's Back button.
    const from = playedFrom.current;
    playedFrom.current = null;
    window.setTimeout(() => {
      if (document.activeElement !== document.body) return;
      const page = document.querySelector('[data-mp-page="active"]');
      (from && page?.contains(from) ? from : page?.querySelector<HTMLElement>('[data-back]'))?.focus();
    });
  }, [stop, pages, go]);

  const selectPage = (key: PageKey) => {
    // The picture lives on the player page; leaving it stops the video (until the mini player, Phase 7).
    if (video && key !== 'player') {
      cameFrom.current = null;
      playback.stop();
    }
    go(key);
  };
  // A controller, or a TV remote that arrives as one: the pages' keys, and the shoulders for the sections.
  usePadInput({
    playing: !!playback.current || video,
    watching,
    toggle: playback.engine.toggle,
    skip: playback.engine.skip,
    next: playback.next,
    previous: playback.previous,
    section: (step) => {
      const to = pages[(pages.findIndex((p) => p.key === page) + step + pages.length) % pages.length];
      if (to && to.key !== page) selectPage(to.key);
    },
    woke: bigPicture.padWoke,
  });

  // Streaming's sections stand in the top bar, in place of the title; not while the page only asks for a folder.
  const partsInBar = !tv && page === 'streaming' && !(library && isEmptyLibrary(library));
  const notifications = <Notifications library={library} quiet={watching} onReviewFiles={tv ? undefined : () => setView({ key: 'settings', tab: 'library' })} />;

  return (
    <NotifyContext.Provider value={showToast}>
      <ImportProvider>
      <PlaylistDialogs>
      <WatchlistDialogs>
      <MissingDialogs>
      <OrganiseDialogs>
      <TileMenuProvider>
      <AppShell
        data-mp-shell=""
        {...windowArrows}
        compact={!tv}
        surface={watching && playback.pictureReady ? 'transparent' : 'solid'}
        // Big Picture has no menu at the side: its bar at the top holds the sections.
        nav={tv ? undefined : (
          <NavRail
            label={strings.nav.label}
            items={pages.map(({ key, icon }) => ({ key, label: pageLabel(key), icon }))}
            activeKey={page}
            onSelect={(key) => selectPage(key as PageKey)}
            variant={drawer.expanded ? 'expanded' : 'rail'}
            brand={BRAND}
            onToggle={drawer.canExpand ? drawer.toggle : undefined}
            footer={({ expanded }) => <AccountMenu profile={PROFILE} compact={!expanded} views={accountViews(appearance, view.tab)} view={view.key} onViewChange={(key) => (key === HELP ? setHelpOpen(true) : setView({ key }))} exit={exit} />}
          />
        )}
        topBar={
          tv ? (
            <TvBar pages={pages} page={page} onSelect={selectPage} onRootBack={bigPicture.rootBack} onOpenHelp={() => setHelpOpen(true)} notifications={notifications} />
          ) : (
            <AppTopBar title={pageLabel(page)} partsRef={partsInBar ? setTopBarPlace : undefined} notifications={notifications} />
          )
        }
        bottomBar={playback.current && songBar ? <NowPlaying library={library} /> : undefined}
        overlays={
          <>
            {/* What comes and goes by itself is no stop for the arrows of a remote. */}
            <div className="mp-passing" data-ps-spatial={tv ? 'skip' : undefined}>
              <ToastRegion toasts={toasts} onDismiss={dismissToast} />
            </div>
            <HelpDialog open={helpOpen} onClose={() => setHelpOpen(false)} />
            {bigPicture.dialogs}
          </>
        }
      >
        {pages.map(({ key }) => (
          <AppShellPage key={key} active={key === page} fill={key === 'player' && video} data-mp-page={key === page ? 'active' : 'idle'} {...(key === 'player' ? {} : arrows)}>
            <TopBarPlace.Provider value={tv ? undefined : key === page ? topBarPlace : null}>
              <PageContent page={key} library={library} onOpenFiles={openFiles} onLeaveVideo={leaveVideo} />
            </TopBarPlace.Provider>
          </AppShellPage>
        ))}
      </AppShell>
      </TileMenuProvider>
      </OrganiseDialogs>
      </MissingDialogs>
      </WatchlistDialogs>
      </PlaylistDialogs>
      </ImportProvider>
      {/* The last thing of the window: it lies over every dialog, one that asks for a name too. */}
      {tv ? <TvKeyboard /> : undefined}
    </NotifyContext.Provider>
  );
}

interface AppProps {
  /** The app was started with files ("Open with", a double-click): it opens on the player. */
  launchedWithFiles?: boolean;
}

/**
 * The main window: the shared shell from the design system, around the player and the media pages. The web build a
 * host serves asks for a password first, and has a format test page at `#formats`.
 */
export function App({ launchedWithFiles = false }: AppProps) {
  const app = (
    <PlaybackProvider greet={!launchedWithFiles}>
      <Main launchedWithFiles={launchedWithFiles} />
    </PlaybackProvider>
  );
  const formats = useFormatsAddress();
  return isWebHost() ? <HostGate>{formats ? <FormatsPage /> : app}</HostGate> : app;
}
