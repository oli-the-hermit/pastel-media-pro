import { createContext, useContext, useEffect, useState, type MutableRefObject, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import {
  IconBookmark, IconButton, IconCheck, IconClose, IconFileImage, IconFileVideo, IconHeart, IconInfo, IconLayers, IconMinus, IconMonitor, IconPlay, IconPlaylistAdd, IconTag, Menu, tidyMenuItems, useContextMenuState,
  type MenuItem, type OpenContextMenu,
} from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { DetailsDialog } from './DetailsDialog';
import { markPlays, type Play } from './history';
import type { LibSeries, LibVideo } from './library';
import type { OrgTitle } from './organise';
import { useNsfwItem } from './nsfwMenu';
import { useOrganiseDialogs } from './OrganiseDialogs';
import { copyPaths, playFor } from './parts';
import { PicturesDialog } from './PicturesDialog';
import { usePlayVideo } from './playback';
import { filmSaved, isSaved, keepOffFeed, likeVideo, saveFilm, seriesKey, setSaved, useSaved, videoLiked, videoOffFeed } from './saved';
import { isClip, isVertical, nextEpisode, seriesState, videoName, videoState } from './streaming';
import { useWatchlistItems } from './WatchlistActions';
import { itemOfFilm, itemOfSeries } from './watchlists';

type History = ReadonlyMap<string, Play>;

/**
 * What a right-click on a tile opens: one menu for the whole app, at the pointer. Without the provider (a page drawn
 * on its own, in a test) a right-click does what the browser does.
 */
const MenuCtx = createContext<OpenContextMenu | null>(null);

export function TileMenuProvider({ children }: { children: ReactNode }) {
  const { openMenu, element } = useContextMenuState();
  return (
    <MenuCtx.Provider value={openMenu}>
      {children}
      {element}
    </MenuCtx.Provider>
  );
}

/**
 * The title a tile's quick actions are for: a film or a clip, or a series. A series' tile may show the `episode` it
 * goes on with (Continue watching): Play and "Mark as watched" are then that episode's.
 */
export type QuickTitle = { video: LibVideo; series?: undefined; episode?: undefined } | { series: LibSeries; episode?: LibVideo; video?: undefined };

/** What a tile's button asks of its menu: to open at the pointer, on a right-click. */
export type OpenAt = MutableRefObject<((e: React.MouseEvent) => void) | null>;

const nameOf = (t: QuickTitle) => (t.series ? t.series.title || strings.videos.unknownSeries : videoName(t.video));

/** Play, over the picture: a film where it was left, a series at the episode it goes on with. */
export function QuickPlay({ title, history }: { title: QuickTitle; history: History }) {
  const play = usePlayVideo();
  const start = () => {
    if (!title.series) return play(title.video);
    const next = nextEpisode(title.series, history);
    if (next) play(next, { source: { series: title.series } });
  };
  return (
    <IconButton surface="overlay" label={strings.videos.playTitle(nameOf(title))} onClick={start}>
      <IconPlay size={20} />
    </IconButton>
  );
}

/**
 * What else can be done with a title from its tile, at the picture's corner and on a right-click: watched or not,
 * saved or not, a watchlist, its labels and collections, its file's details, and, on a tile that plays (Continue
 * watching), its page and off Continue watching.
 */
export function QuickMenu({ title, history, onOpen, onHide, openAt }: { title: QuickTitle; history: History; onOpen?: () => void; onHide?: () => void; openAt: OpenAt }) {
  const play = usePlayVideo();
  const notify = useNotify();
  const saved = useSaved();
  const lists = useWatchlistItems();
  const organise = useOrganiseDialogs();
  const nsfw = useNsfwItem();
  const openMenu = useContext(MenuCtx);
  const [details, setDetails] = useState(false);
  const [picturing, setPicturing] = useState(false);
  const failed = (e: unknown) => notify(strings.playlists.failed(String(e)), 'error');
  const trying = (work: Promise<unknown>) => void work.catch(failed);
  const name = nameOf(title);

  const { video, series, episode } = title;
  const own: OrgTitle = series ? { series } : { video };
  // The episode a series goes on with is not watched yet: marking it moves the series on to the next one.
  const watched = episode ? false : series ? seriesState(series, history) === 'watched' : (playFor(video, history)?.finished ?? false);
  const resumes = series ? seriesState(series, history) === 'progress' : videoState(video, history) === 'progress';
  const kept = series ? isSaved(saved, 'series', seriesKey(series)) : filmSaved(saved, video);
  const start = () => {
    if (!series) return play(video);
    const next = nextEpisode(series, history);
    if (next) play(next, { source: { series } });
  };
  const items: MenuItem[] = tidyMenuItems([
    { key: 'play', label: resumes ? strings.videos.resumeShort : strings.videos.play, icon: <IconPlay size={16} />, onSelect: start },
    !!onOpen && { key: 'open', label: strings.mine.openTitle, icon: series ? <IconMonitor size={16} /> : <IconFileVideo size={16} />, onSelect: onOpen },
    {
      key: 'watched',
      label: watched ? strings.mine.markUnwatched : strings.mine.markWatched,
      icon: <IconCheck size={16} />,
      onSelect: () => trying(markPlays(episode ? copyPaths(episode) : series ? series.episodes.flatMap(copyPaths) : copyPaths(video), !watched)),
    },
    {
      key: 'save',
      label: kept ? strings.mine.unsave : strings.mine.save,
      icon: <IconBookmark size={16} />,
      onSelect: () => trying(series ? setSaved('series', seriesKey(series), !kept) : saveFilm(saved, video)),
    },
    // An upright video is liked: its own list, beside Saved.
    !series && isVertical(video) && { key: 'like', label: videoLiked(saved, video) ? strings.verticals.unlike : strings.verticals.like, icon: <IconHeart size={16} filled={videoLiked(saved, video)} />, onSelect: () => trying(likeVideo(saved, video)) },
    // Out of the feed, or back into it: one that is out stays in the section's Hidden group.
    !series && isVertical(video) && { key: 'feed', label: videoOffFeed(saved, video) ? strings.feed.showAgain : strings.feed.hide, icon: <IconMinus size={16} />, onSelect: () => trying(keepOffFeed(saved, video, !videoOffFeed(saved, video))) },
    { key: 'watchlist', label: strings.watchlists.addTo, icon: <IconPlaylistAdd size={16} />, items: lists(series ? itemOfSeries(series) : itemOfFilm(video)) },
    { key: 'labels', label: strings.organise.labelsMenu, icon: <IconTag size={16} />, onSelect: () => organise.labels([own]) },
    { key: 'collections', label: strings.organise.collectionsMenu, icon: <IconLayers size={16} />, onSelect: () => organise.collections([own]) },
    nsfw(own, name),
    // A clip's tile is its picture: another frame of the video, or an image of the person's own, from here.
    !series && isDesktop() && isClip(video) && { key: 'picture', label: strings.pictures.menuOne, icon: <IconFileImage size={16} />, onSelect: () => setPicturing(true) },
    !series && isDesktop() && { key: 'details', label: strings.details.menu, icon: <IconInfo size={16} />, onSelect: () => setDetails(true) },
    !!onHide && { key: 'hide', label: strings.mine.hide, icon: <IconClose size={16} />, onSelect: onHide },
  ]);

  // The tile's button opens the same menu at the pointer.
  useEffect(() => {
    openAt.current = openMenu ? (e) => openMenu(e, items) : null;
    return () => {
      openAt.current = null;
    };
  });

  return (
    <>
      <Menu align="end" ariaLabel={strings.videos.episodeMenu(name)} items={items} triggerSize="sm" triggerSurface="overlay" />
      {/* Drawn at the page's end, not in the tile's corner: the patch the menu's button stands on is blurred, and what
          is blurred keeps a dialog inside it. */}
      {video && (details || picturing)
        ? createPortal(
            <>
              {details ? <DetailsDialog video={video} onClose={() => setDetails(false)} /> : undefined}
              {picturing ? <PicturesDialog target={{ kind: 'movie', key: video.path, name }} only="backdrop" onClose={() => setPicturing(false)} /> : undefined}
            </>,
            document.body,
          )
        : undefined}
    </>
  );
}
