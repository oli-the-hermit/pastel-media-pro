import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import {
  IconArrowDown, IconArrowUp, IconButton, IconClose, IconCopy, IconExternal, IconEye, IconEyeOff, IconFileImage, IconFolderOpen, IconFullscreen, IconFullscreenExit, IconHeart,
  IconInfo, IconMinus, IconPlay, IconPlaylistAdd, IconRepeat, IconSoundOff, IconSoundOn, Menu, Slider, Spinner, TextButton, formatTime, isBlockingOverlayOpen, tidyMenuItems,
  type MenuItem,
} from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { useBigPicture } from '../shell/bigPicture';
import { useNotify } from '../shell/notify';
import { pageKeyFor, pageMouseFor } from '../shell/pageKeys';
import { TYPING } from '../shell/shortcuts';
import { strings } from '../strings';
import { openClipFolder, openClipPage } from './corrections';
import { DetailsDialog } from './DetailsDialog';
import { usePoster, type LibVideo } from './library';
import { PicturesDialog } from './PicturesDialog';
import { usePlayback, type VideoSource } from './playback';
import { useRemembered } from './remember';
import { keepOffFeed, likeVideo, useSaved, videoLiked, videoOffFeed } from './saved';
import { useLatest } from './steady';
import { videoName } from './streaming';
import { clipLine } from './VideoPages';
import { JUST_LEFT_MS, useFullScreen, usePictureBehind, useVideoHole, useWatchingIdle } from './VideoView';
import { useWatchlistItems } from './WatchlistActions';
import { itemOfFilm } from './watchlists';

/** How far the left and right arrows go, in seconds: as the player's. */
const SKIP_S = 5;
/** A wheel is turned anew once it was still for this long; a turn that goes on moves again only after `WHEEL_AGAIN_MS`. */
const WHEEL_QUIET_MS = 160;
const WHEEL_AGAIN_MS = 700;
/** How far a finger moves, up or down, to mean the next or the one before. */
const SWIPE_PX = 60;
/** How long "Undo" stays after a video was taken out of the feed. */
const UNDO_MS = 7000;
/** How long one picture takes to slide away for the next (the stylesheet's `--mp-feed-slide`). */
const SLIDE_MS = 260;

const isBoolean = (v: unknown) => typeof v === 'boolean';

interface FeedViewProps {
  /** Closes the feed: back to the page it was opened on. Stops the video when not given. */
  onBack?: () => void;
}

/**
 * The upright videos' feed: one video at a time in a 9:16 frame as tall as the page, black around it, the next and
 * the one before a turn of the wheel, a swipe or an arrow key away. Like `VideoView`, the picture is drawn behind
 * the page and the frame is a hole onto it; until the picture is up the frame shows the video's own still, which
 * slides in from where the next one comes.
 *
 * Over the picture: the video's name and facts, a thin bar to seek with, and beside it Like, "Don't show in the
 * feed", a menu, sound and full screen. The eye (or H) puts all of that away, and the choice is kept.
 */
export function FeedView({ onBack }: FeedViewProps) {
  const playback = usePlayback();
  const { video, source, playVideo, stop, setVideoBox } = playback;
  const media = playback.engine;
  const ready = playback.pictureReady;
  const saved = useSaved();
  const notify = useNotify();
  const watchlists = useWatchlistItems();
  const bigPicture = useBigPicture();
  const fullscreen = useFullScreen();
  const desktop = isDesktop();
  const leave = onBack ?? stop;
  const root = useRef<HTMLDivElement>(null);
  const hole = useRef<HTMLDivElement>(null);
  const [bare, setBare] = useRemembered<boolean>('pastelmedia_feed_bare', false, isBoolean);
  const [loop, setLoop] = useRemembered<boolean>('pastelmedia_feed_loop', true, isBoolean);
  const [details, setDetails] = useState(false);
  const [picturing, setPicturing] = useState(false);
  /** The video that was just taken out of the feed, and where it was in the list. */
  const [undo, setUndo] = useState<{ video: LibVideo; at: number } | null>(null);
  /** The picture that slides away: the one of the video that was left. */
  const [slide, setSlide] = useState<{ key: string; image?: string; dir: 1 | -1 } | null>(null);
  const [scrub, setScrub] = useState<number | null>(null);
  const idle = useWatchingIdle(ready && media.playing, details || picturing || !!undo);

  // What can be played of the list, in its order. The feed stops at its two ends; only a video that ends by itself
  // goes round to the first.
  const list = useMemo(() => (source?.list ?? []).filter((v) => !v.missing), [source]);
  const at = video ? list.findIndex((v) => v.id === video.id) : -1;
  const previous = at > 0 ? list[at - 1] : undefined;
  const next = at >= 0 && at < list.length - 1 ? list[at + 1] : undefined;
  const image = usePoster(video ? (video.backdrop ?? video.still ?? video.poster) : null, 'full');

  useVideoHole(hole, setVideoBox);
  usePictureBehind(ready);

  const go = useCallback(
    (to: LibVideo | undefined, dir: 1 | -1, from: VideoSource | null = source) => {
      if (!to || !from || !video) return;
      setSlide({ key: video.path, image, dir });
      setScrub(null);
      playVideo(to, { source: from, fromStart: true });
    },
    [source, video, image, playVideo],
  );
  useEffect(() => {
    if (!slide) return;
    const timer = window.setTimeout(() => setSlide(null), SLIDE_MS);
    return () => window.clearTimeout(timer);
  }, [slide]);

  // A video that ends plays again, or, when the person chose so, the next one follows (after the last, the first).
  const atEnd = useLatest(() => {
    if (!loop && list.length > 1) return go(next ?? list[0], 1);
    media.seek(0);
    media.play();
  });
  const ended = ready && media.ended;
  useEffect(() => {
    if (ended) atEnd();
  }, [ended, atEnd]);

  // The feed has the keys from the start, without a click on it first.
  const id = video?.id;
  useEffect(() => {
    if (!root.current?.contains(document.activeElement)) root.current?.focus({ preventScroll: true });
  }, [id]);

  const failed = (e: unknown) => notify(strings.playlists.failed(String(e)), 'error');
  const liked = !!video && videoLiked(saved, video);
  const off = !!video && videoOffFeed(saved, video);
  const hide = () => {
    if (!video || !source) return;
    // In the group of the hidden ones the button shows a video again, and it stays where it is.
    if (off) return void keepOffFeed(saved, video, false).catch(failed);
    const gone = video;
    const to = next ?? previous;
    void keepOffFeed(saved, gone, true).then(() => {
      // The last one of the list: there is nothing left to show.
      if (!to) {
        notify(strings.feed.hidden, 'info');
        return leave();
      }
      setUndo({ video: gone, at });
      go(to, next ? 1 : -1, { ...source, list: list.filter((v) => v.id !== gone.id) });
    }, failed);
  };
  const takeBack = () => {
    if (!undo || !source) return;
    const { video: back, at: where } = undo;
    setUndo(null);
    void keepOffFeed(saved, back, false).then(() => go(back, -1, { ...source, list: [...list.slice(0, where), back, ...list.slice(where)] }), failed);
  };
  useEffect(() => {
    if (!undo) return;
    const timer = window.setTimeout(() => setUndo(null), UNDO_MS);
    return () => window.clearTimeout(timer);
  }, [undo]);

  // Esc and Backspace go back one layer, as in a film (ux.md §6): out of full screen first, then out of the feed.
  const { leftAt } = fullscreen;
  const back = useLatest(() => {
    if (document.fullscreenElement) return void document.exitFullscreen().catch(() => {});
    if (performance.now() - leftAt.current < JUST_LEFT_MS) return;
    leave();
  });
  // The feed's keys come before the player's own (where the up and down arrows are the volume) and the pages'.
  const onKey = useLatest((e: KeyboardEvent) => {
    if (e.defaultPrevented || e.ctrlKey || e.altKey || e.metaKey || isBlockingOverlayOpen()) return;
    const el = e.target instanceof Element ? e.target : null;
    if (el?.closest(`${TYPING}, [role="menu"]`)) return;
    const done = (act: () => void) => {
      e.preventDefault();
      act();
    };
    if (pageKeyFor(e) === 'back') return done(back);
    // A slider's arrows are its own.
    if (el?.closest('[role="slider"]')) return;
    const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
    if (key === 'ArrowDown' || key === 'PageDown') done(() => go(next, 1));
    else if (key === 'ArrowUp' || key === 'PageUp') done(() => go(previous, -1));
    else if (key === 'ArrowLeft') done(() => media.skip(-SKIP_S));
    else if (key === 'ArrowRight') done(() => media.skip(SKIP_S));
    else if (key === 'h') done(() => setBare(!bare));
    else if (key === 'f') done(fullscreen.onToggle);
  });
  useEffect(() => {
    const key = (e: KeyboardEvent) => onKey(e);
    // A mouse's back button closes the feed too.
    const mouse = (e: MouseEvent) => {
      if (e.defaultPrevented || isBlockingOverlayOpen() || pageMouseFor(e) !== 'back') return;
      e.preventDefault();
      back();
    };
    window.addEventListener('keydown', key, true);
    window.addEventListener('mouseup', mouse);
    return () => {
      window.removeEventListener('keydown', key, true);
      window.removeEventListener('mouseup', mouse);
    };
  }, [onKey, back]);

  // One turn of the wheel is one video, however many steps the turn is made of.
  const wheel = useRef({ last: 0, moved: 0 });
  const onWheel = (e: React.WheelEvent) => {
    const el = e.target instanceof Element ? e.target : null;
    if (Math.abs(e.deltaY) < 4 || isBlockingOverlayOpen() || el?.closest('[role="menu"], [role="dialog"]')) return;
    const now = performance.now();
    const fresh = now - wheel.current.last > WHEEL_QUIET_MS;
    wheel.current.last = now;
    if (!fresh && now - wheel.current.moved < WHEEL_AGAIN_MS) return;
    wheel.current.moved = now;
    if (e.deltaY > 0) go(next, 1);
    else go(previous, -1);
  };
  // A finger: up for the next one, down for the one before; a tap plays or pauses, as a click does.
  const touch = useRef<{ id: number; y: number } | null>(null);
  const swiped = useRef(false);
  const onPointerDown = (e: React.PointerEvent) => {
    swiped.current = false;
    touch.current = e.pointerType === 'mouse' ? null : { id: e.pointerId, y: e.clientY };
  };
  const onPointerUp = (e: React.PointerEvent) => {
    const from = touch.current;
    touch.current = null;
    if (!from || from.id !== e.pointerId) return;
    const moved = e.clientY - from.y;
    if (Math.abs(moved) < SWIPE_PX) return;
    swiped.current = true;
    if (moved < 0) go(next, 1);
    else go(previous, -1);
  };
  const onPress = () => {
    if (swiped.current) swiped.current = false;
    else media.toggle();
  };

  if (!video) return null;
  const name = videoName(video);
  const line = clipLine(video);
  const url = video.url ?? '';
  const length = media.duration > 0 ? media.duration : (video.duration ?? 0);
  const now = Math.min(scrub ?? media.currentTime, length);
  const items: MenuItem[] = tidyMenuItems([
    desktop && { key: 'details', label: strings.details.menu, icon: <IconInfo size={16} />, onSelect: () => setDetails(true) },
    desktop && !bigPicture && {
      key: 'folder',
      label: strings.feed.folder,
      icon: <IconFolderOpen size={16} />,
      onSelect: () => void openClipFolder(video.path).catch((e) => notify(strings.feed.folderFailed(String(e)), 'error')),
    },
    !!url && desktop && !bigPicture && {
      key: 'page',
      label: strings.clips.openPage,
      icon: <IconExternal size={16} />,
      onSelect: () => void openClipPage(video.path).catch((e) => notify(strings.clips.pageFailed(String(e)), 'error')),
    },
    !!url && { key: 'link', label: strings.clips.copyLink, icon: <IconCopy size={16} />, onSelect: () => void navigator.clipboard?.writeText(url).then(() => notify(strings.clips.linkCopied, 'info'), () => {}) },
    { key: 'watchlist', label: strings.watchlists.addTo, icon: <IconPlaylistAdd size={16} />, items: watchlists(itemOfFilm(video)) },
    desktop && { key: 'picture', label: strings.pictures.menuOne, icon: <IconFileImage size={16} />, onSelect: () => setPicturing(true) },
    { key: 'loop', label: strings.feed.loop, icon: <IconRepeat size={16} />, checked: loop, keepOpen: true, onSelect: () => setLoop(!loop) },
  ]);
  const feedName = source?.feed?.name ?? '';
  const still = (key: string, picture: string | undefined, move: string) => (
    <span key={key} className={`mp-feed-still ${move}`} style={picture ? { backgroundImage: `url("${picture}")` } : undefined} />
  );
  const classes = ['mp-video', 'mp-feed', ready ? 'has-picture' : '', bare ? 'is-bare' : '', idle ? 'is-idle' : ''].filter(Boolean).join(' ');
  return (
    <div ref={root} className={classes} role="region" aria-label={strings.feed.label(feedName)} aria-busy={!ready} tabIndex={-1} onWheel={onWheel}>
      <div className="mp-feed-frame">
        <div className="mp-video-hole mp-feed-hole" ref={hole} data-ready={ready ? '' : undefined}>
          {slide ? still(`left:${slide.key}`, slide.image, slide.dir > 0 ? 'is-leaving-up' : 'is-leaving-down') : undefined}
          {ready ? undefined : still(`now:${video.path}`, image, slide ? (slide.dir > 0 ? 'is-arriving-up' : 'is-arriving-down') : '')}
        </div>
        {/* The picture takes a click, a tap and a swipe; the keyboard has Space for it, and the arrows. */}
        <div className="mp-feed-picture" onPointerDown={onPointerDown} onPointerUp={onPointerUp} onPointerCancel={() => (touch.current = null)} onClick={onPress} />
        {ready ? undefined : (
          <div className="mp-feed-mark mp-feed-wait">
            <Spinner size="lg" />
          </div>
        )}
        {ready && !media.playing && !media.ended && !media.waiting ? (
          <div className="mp-feed-mark" aria-hidden="true">
            <IconPlay size={56} />
          </div>
        ) : undefined}
        <div className="mp-feed-chrome mp-feed-meta">
          <span className="mp-feed-name">{name}</span>
          {line ? <span className="mp-feed-line">{line}</span> : undefined}
        </div>
        <Slider
          className="mp-feed-chrome mp-feed-seek"
          size="sm"
          knob="hover"
          surface="overlay"
          label={strings.feed.seek}
          min={0}
          max={Math.max(length, 0.1)}
          step={length > 60 ? 1 : 0.1}
          keyStep={SKIP_S}
          value={now}
          disabled={!ready || length <= 0}
          onChange={setScrub}
          onChangeEnd={(to) => {
            media.seek(to);
            setScrub(null);
          }}
          valueText={(to) => strings.feed.time(formatTime(to), formatTime(length))}
          preview={(to) => formatTime(to)}
        />
        <div className="mp-feed-chrome mp-feed-side">
          <IconButton surface="overlay" label={strings.feed.previous} disabled={!previous} onClick={() => go(previous, -1)}>
            <IconArrowUp size={20} />
          </IconButton>
          <IconButton surface="overlay" label={strings.feed.next} disabled={!next} onClick={() => go(next, 1)}>
            <IconArrowDown size={20} />
          </IconButton>
          <IconButton surface="overlay" label={liked ? strings.verticals.unlike : strings.verticals.like} pressed={liked} onClick={() => void likeVideo(saved, video).catch(failed)}>
            <IconHeart size={20} filled={liked} />
          </IconButton>
          <IconButton surface="overlay" label={off ? strings.feed.showAgain : strings.feed.hide} pressed={off} onClick={hide}>
            <IconMinus size={20} />
          </IconButton>
          <Menu align="end" ariaLabel={strings.feed.more(name)} items={items} triggerSurface="overlay" />
          <IconButton surface="overlay" label={media.muted ? strings.feed.unmute : strings.feed.mute} pressed={media.muted} onClick={media.toggleMute}>
            {media.muted ? <IconSoundOff size={20} /> : <IconSoundOn size={20} />}
          </IconButton>
          <IconButton surface="overlay" label={fullscreen.active ? strings.feed.exitFullscreen : strings.feed.fullscreen} onClick={fullscreen.onToggle}>
            {fullscreen.active ? <IconFullscreenExit size={20} /> : <IconFullscreen size={20} />}
          </IconButton>
        </div>
        {undo ? (
          <div className="mp-feed-undo" role="status">
            <span>{strings.feed.hidden}</span>
            <TextButton surface="overlay" onClick={takeBack}>
              {strings.feed.undo}
            </TextButton>
          </div>
        ) : undefined}
      </div>
      {feedName || at >= 0 ? (
        <div className="mp-feed-chrome mp-feed-place">
          <span className="mp-feed-of">{feedName}</span>
          {at >= 0 ? <span className="mp-feed-count">{strings.feed.place(at + 1, list.length)}</span> : undefined}
        </div>
      ) : undefined}
      <div className="mp-feed-corner">
        <IconButton surface="overlay" label={bare ? strings.feed.showControls : strings.feed.hideControls} pressed={bare} onClick={() => setBare(!bare)}>
          {bare ? <IconEyeOff size={20} /> : <IconEye size={20} />}
        </IconButton>
        <IconButton surface="overlay" label={strings.feed.close} data-back="" onClick={leave}>
          <IconClose size={20} />
        </IconButton>
      </div>
      {details || picturing
        ? createPortal(
            <>
              {details ? <DetailsDialog video={video} onClose={() => setDetails(false)} /> : undefined}
              {picturing ? <PicturesDialog target={{ kind: 'movie', key: video.path, name }} only="backdrop" onClose={() => setPicturing(false)} /> : undefined}
            </>,
            document.body,
          )
        : undefined}
    </div>
  );
}
