import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, IconPrevious, IconSkip, IconViewList, isBlockingOverlayOpen, PlayerControl, SheetFrame, VideoPlayer } from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { isBigPicture, leaveBigPicture, useBigPicture } from '../shell/bigPicture';
import { pageKeyFor, pageMouseFor } from '../shell/pageKeys';
import { strings } from '../strings';
import { engine } from './engine';
import type { Library } from './library';
import { usePlayback, type VideoBox } from './playback';
import { frameAt, useScrub } from './scrub';
import { videoName } from './streaming';
import { useTracks } from './useTracks';
import { useUpNext } from './useUpNext';
import { EndScreen, EpisodesPanel, UpNext } from './VideoExtras';
import { shownChapters, SKIP_SHOWN, skipsOf } from './watching';
import { asPart } from './parts';

/** How long the controls stay after the last move or key, as the design system's players. */
const IDLE_MS = 2600;
/** How wide a frame is drawn over the timeline (an upright one, how tall): as large as it was made. */
const SCRUB_SIZE = 240;

/**
 * True once nothing has moved for a while, while a video plays: the player hides its controls and the pointer.
 * It listens on the window and only counts a pointer that really moved: the picture is drawn by the engine behind
 * the page, where the design system's own timer (VideoPlayer `autoHide`) kept being woken with nothing moving.
 * A pause, a move, a press or a key brings the controls back; an open menu or dialog keeps them, and so does `held`.
 */
export function useWatchingIdle(playing: boolean, held: boolean): boolean {
  const [idle, setIdle] = useState(false);
  const isPlaying = useRef(playing);
  isPlaying.current = playing && !held;
  const wake = useRef<() => void>(() => {});
  useEffect(() => {
    let timer = 0;
    const arm = (ms: number) => {
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        if (isPlaying.current && !isBlockingOverlayOpen()) setIdle(true);
        else arm(500);
      }, ms);
    };
    wake.current = () => {
      setIdle(false);
      arm(IDLE_MS);
    };
    let at = { x: NaN, y: NaN };
    const moved = (e: PointerEvent) => {
      if (e.screenX === at.x && e.screenY === at.y) return;
      at = { x: e.screenX, y: e.screenY };
      wake.current();
    };
    const acted = () => wake.current();
    window.addEventListener('pointermove', moved);
    window.addEventListener('pointerdown', acted);
    window.addEventListener('keydown', acted);
    window.addEventListener('wheel', acted, { passive: true });
    arm(IDLE_MS);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener('pointermove', moved);
      window.removeEventListener('pointerdown', acted);
      window.removeEventListener('keydown', acted);
      window.removeEventListener('wheel', acted);
    };
  }, []);
  // Paused or ended: the controls come back, and the wait starts again when it plays.
  useEffect(() => {
    if (!playing || held) wake.current();
  }, [playing, held]);
  return idle;
}

/**
 * Full screen, kept by the page's root. The player's own would put a black sheet between the page and the picture,
 * which the engine draws behind the window; the root has none. The stylesheet then spreads the player over the page.
 *
 * In Big Picture the window is over the whole screen already, so a video always lies over all of it, with no full
 * screen of the page's own (leaving that one would take the window out of full screen too). The player's button
 * then says "exit full screen", and does: it leaves Big Picture.
 */
export function useFullScreen(): { active: boolean; onToggle: () => void; leftAt: { current: number } } {
  const [active, setActive] = useState(false);
  const bigPicture = useBigPicture();
  // When full screen was last left: the Esc that left it is not also a Back.
  const leftAt = useRef(-Infinity);
  useEffect(() => {
    const root = document.documentElement;
    const sync = () => {
      const on = document.fullscreenElement === root;
      if (!on) leftAt.current = performance.now();
      setActive(on);
      root.classList.toggle('mp-full-screen', on || isBigPicture());
    };
    document.addEventListener('fullscreenchange', sync);
    return () => {
      document.removeEventListener('fullscreenchange', sync);
      root.classList.remove('mp-full-screen');
      if (document.fullscreenElement === root) void document.exitFullscreen().catch(() => {});
    };
  }, []);
  useEffect(() => {
    if (!bigPicture) return;
    const root = document.documentElement;
    root.classList.add('mp-full-screen');
    return () => {
      if (document.fullscreenElement !== root) root.classList.remove('mp-full-screen');
    };
  }, [bigPicture]);
  const onToggle = useCallback(() => {
    if (isBigPicture()) void leaveBigPicture();
    else if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    else void document.documentElement.requestFullscreen?.().catch(() => {});
  }, []);
  return { active: active || bigPicture, onToggle, leftAt };
}

/** A key that left full screen may still arrive after it: for this long it does nothing more. */
export const JUST_LEFT_MS = 400;

/**
 * Puts the picture where `hole` is, and keeps it there as the page changes size. In the desktop app mpv is told
 * where the hole is as margins of the window (spike S7); in the browser the playback's video element is moved into
 * the hole's box.
 */
export function useVideoHole(hole: React.RefObject<HTMLElement>, setVideoBox: (box: VideoBox) => void): void {
  useEffect(() => {
    const native = isDesktop();
    const apply = () => {
      const r = hole.current?.getBoundingClientRect();
      if (!native) {
        setVideoBox(r ? { left: r.left, top: r.top, width: r.width, height: r.height } : null);
        return;
      }
      const w = window.innerWidth;
      const h = window.innerHeight;
      const m = r ? [r.left / w, 1 - r.right / w, r.top / h, 1 - r.bottom / h] : [0, 0, 0, 0];
      ['left', 'right', 'top', 'bottom'].forEach((side, i) => void engine.set(`video-margin-ratio-${side}`, String(Math.max(0, m[i]))).catch(() => {}));
    };
    apply();
    const ro = new ResizeObserver(apply);
    if (hole.current) ro.observe(hole.current);
    window.addEventListener('resize', apply);
    return () => {
      ro.disconnect();
      window.removeEventListener('resize', apply);
      if (!native) setVideoBox(null);
    };
  }, [hole, setVideoBox]);
}

/** The page is see-through only while there is a picture behind it. */
export function usePictureBehind(ready: boolean): void {
  useEffect(() => {
    if (!ready) return;
    document.documentElement.classList.add('mp-video-on');
    return () => document.documentElement.classList.remove('mp-video-on');
  }, [ready]);
}

/** How high the controls stand over the picture, about: subtitles move up out of their way while they show. */
const DOCK = 120;

interface VideoViewProps {
  library?: Library | null;
  /** The player's Back button: leaves the video. Stops it when not given. */
  onBack?: () => void;
}

/**
 * The playing video, filling the page. The picture is drawn behind the page: the player's middle is a hole, and
 * the page turns see-through there once the picture is up. Until then the player is solid, with the design
 * system's spinner (`useVideoHole`, `usePictureBehind`).
 */
export function VideoView({ library = null, onBack }: VideoViewProps) {
  const playback = usePlayback();
  const hole = useRef<HTMLDivElement>(null);
  const player = useRef<HTMLDivElement>(null);
  const episodesButton = useRef<HTMLButtonElement>(null);
  const [episodes, setEpisodes] = useState(false);
  const bigPicture = useBigPicture();
  const video = playback.video;
  const ready = playback.pictureReady;
  const { setVideoBox } = playback;
  const idle = useWatchingIdle(ready && playback.engine.playing, episodes);
  const fullscreen = useFullScreen();
  const tracks = useTracks(playback);
  const series = playback.source?.series;
  const { source, nextVideo, previousVideo, playVideo, stop } = playback;
  const leave = onBack ?? stop;
  // A film in several files goes on with its next part by itself, with no card: it is one film.
  const following = video?.part && nextVideo?.part ? nextVideo : null;
  const ended = playback.engine.ended;
  const followed = useRef('');
  useEffect(() => {
    if (!ready || !ended || !following || !video || followed.current === video.path) return;
    followed.current = video.path;
    playVideo(following, { source: source ?? undefined, fromStart: true });
  }, [ready, ended, following, video, source, playVideo]);
  const upNext = useUpNext({
    video,
    next: following ? null : nextVideo,
    ready,
    media: playback.engine,
    chapters: tracks.chapters,
    onPlay: (watched) => nextVideo && playVideo(nextVideo, { source: source ?? undefined, watched }),
    onStop: leave,
  });

  // Esc and Backspace go back one layer, as on every page (ux.md §6): out of full screen first (Esc does that by
  // itself in a browser), then the list of episodes, then the video, as its Back button.
  const { leftAt } = fullscreen;
  useEffect(() => {
    const step = () => {
      if (document.fullscreenElement) return void document.exitFullscreen().catch(() => {});
      if (performance.now() - leftAt.current < JUST_LEFT_MS) return;
      if (episodes) setEpisodes(false);
      else leave();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || isBlockingOverlayOpen() || pageKeyFor(e) !== 'back') return;
      e.preventDefault();
      step();
    };
    // A mouse's back button does the same (ux.md §6, 2026-12-10); forward does nothing in a video.
    const onMouse = (e: MouseEvent) => {
      if (e.defaultPrevented || isBlockingOverlayOpen() || pageMouseFor(e) !== 'back') return;
      e.preventDefault();
      step();
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('mouseup', onMouse);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('mouseup', onMouse);
    };
  }, [episodes, leave, leftAt]);

  // The list of episodes was put away with the focus in it: the button that opened it has it again.
  const hadEpisodes = useRef(false);
  useEffect(() => {
    if (hadEpisodes.current && !episodes && document.activeElement === document.body) episodesButton.current?.focus({ preventScroll: true });
    hadEpisodes.current = episodes;
  }, [episodes]);

  // The player's own keys (J, L, F, C, 0 to 9) work from the start, without a click on it first.
  useEffect(() => {
    if (ready && !player.current?.contains(document.activeElement)) player.current?.focus({ preventScroll: true });
  }, [ready]);
  // The engine draws the subtitles into the picture: they stand above the controls while those show.
  const raised = ready && !idle;
  useEffect(() => {
    if (!isDesktop()) return;
    const height = hole.current?.clientHeight ?? 0;
    const lift = raised && height > 0 ? Math.min(25, Math.round((DOCK / height) * 100)) : 0;
    void engine.set('sub-pos', String(100 - lift)).catch(() => {});
  }, [raised]);

  useVideoHole(hole, setVideoBox);
  usePictureBehind(ready);

  // Loading: the surface shows its spinner (it does while a playing video waits), not the big Play button.
  const engineState = playback.engine;
  const media = useMemo(() => (ready ? engineState : { ...engineState, playing: true, waiting: true }), [ready, engineState]);

  const chapters = useMemo(() => shownChapters(tracks.chapters), [tracks.chapters]);
  const skips = useMemo(() => skipsOf(tracks.chapters, media.duration), [tracks.chapters, media.duration]);
  // Small frames of the video over the timeline, once the app has made them (scrub.rs): only the time until then.
  const scrub = useScrub(video?.path);
  const seekPreview = useMemo(() => {
    if (!scrub) return undefined;
    return (time: number) => {
      const frame = frameAt(scrub, time);
      return frame ? <SheetFrame src={scrub.urls[frame.sheet]} columns={scrub.columns} rows={frame.rows} index={frame.index} aspectRatio={scrub.width / scrub.height} size={SCRUB_SIZE} /> : null;
    };
  }, [scrub]);
  if (!video) return null;
  const now = media.currentTime;
  const skip = ready && !media.ended ? skips.find((s) => now >= s.from && now < s.to - 1 && (!idle || now - s.from < SKIP_SHOWN)) : undefined;
  const number = strings.videos.episodeShort(video.season, video.episode);
  return (
    <div className={ready ? 'mp-video has-picture' : 'mp-video'} aria-busy={!ready}>
      <VideoPlayer
        media={media}
        variant="movie"
        controls="overlay"
        fill
        autoHide={false}
        idle={idle}
        // In Big Picture the arrows are a remote's: up to Back, down to the controls. Elsewhere only a controller's.
        dpad={bigPicture || undefined}
        className="mp-video-player"
        ref={player}
        title={series ? video.episodeTitle || strings.videos.episodeNumber(video.episode, video.lastEpisode) : videoName(video)}
        overline={[series?.title, number].filter(Boolean).join(' · ') || (video.part ? strings.videos.partOf(video.part.index + 1, video.part.of) : undefined)}
        chapters={chapters.length > 0 ? chapters : undefined}
        seekPreview={seekPreview}
        captions={tracks.captions}
        settings={tracks.settings}
        fullscreen={fullscreen}
        onNext={nextVideo ? playback.next : undefined}
        hasNext={!!nextVideo}
        tools={
          series ? (
            <PlayerControl ref={episodesButton} variant="ghost" size="sm" surface="overlay" label={strings.watch.episodes} pressed={episodes} onClick={() => setEpisodes(!episodes)}>
              <IconViewList size={18} />
            </PlayerControl>
          ) : video.part && previousVideo?.part ? (
            // A film in parts: the way back to the part before this one (the dock's own Next goes on to the next).
            <PlayerControl variant="ghost" size="sm" surface="overlay" label={strings.videos.previousPart} onClick={playback.previous}>
              <IconPrevious size={18} />
            </PlayerControl>
          ) : undefined
        }
        corner={
          upNext.shown && nextVideo && !following && !episodes ? (
            <UpNext next={nextVideo} series={series} state={upNext} />
          ) : skip && !episodes ? (
            <Button size="lg" icon={<IconSkip size={18} />} onClick={() => media.seek(skip.to)}>
              {strings.watch.skip[skip.kind]}
            </Button>
          ) : undefined
        }
        panel={episodes && series ? <EpisodesPanel series={series} current={video} onPlay={(e) => playVideo(e, { source: { series } })} onClose={() => setEpisodes(false)} /> : undefined}
        ending={
          ready && media.ended && !upNext.shown && !following ? (
            <EndScreen
              video={video}
              next={nextVideo}
              library={library}
              onNext={upNext.playNow}
              // A film in parts starts over at its first part.
              onAgain={() => playVideo(video.part ? asPart(video, 0) : video, { fromStart: true, source: source ?? undefined })}
              onPlay={(v) => playVideo(v)}
            />
          ) : undefined
        }
        onBack={leave}
      >
        <div className="mp-video-hole" ref={hole} />
      </VideoPlayer>
    </div>
  );
}
