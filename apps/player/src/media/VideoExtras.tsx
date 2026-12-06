/** What lies over a playing video: the next episode near the end, the list of episodes, and what else there is once it ended. */
import { useEffect, useRef, useState } from 'react';
import { Button, IconButton, IconClose, IconFileVideo, IconPlay, IconReset, MediaRow, PanelHeader, Select, UpNextCard } from '@pastel-studio/react';
import { byRemote } from '../shell/bigPicture';
import { strings } from '../strings';
import { useHistory } from './history';
import { usePoster, type Library, type LibSeries, type LibVideo } from './library';
import { useMissing } from './missing';
import { useTitleInfo } from './online';
import { isClip, videoName } from './streaming';
import type { UpNextState } from './useUpNext';
import { EpisodeTile, seasonName, seasonOf, seasonsOf, VideoTile } from './VideoPages';
import { filesOf, hasFile } from './parts';

/** Gives the focus to `el` when it is pressed like a button, else to the first thing in it that is. */
function focusOn(el: HTMLElement | null | undefined): void {
  const to = el?.matches('button, a[href]') ? el : el?.querySelector<HTMLElement>('button:not(:disabled), a[href]');
  to?.focus({ preventScroll: true, focusVisible: true } as FocusOptions);
}

/** The next episode, over the end of one. */
export function UpNext({ next, series, state }: { next: LibVideo; series?: LibSeries; state: UpNextState }) {
  const image = usePoster(next.still ?? next.backdrop ?? series?.backdrop);
  const number = strings.videos.episodeNumber(next.episode, next.lastEpisode);
  return (
    <UpNextCard
      title={series ? next.episodeTitle || number : videoName(next)}
      overline={series ? [next.season ? strings.videos.season(next.season) : '', next.episodeTitle ? number : ''].filter(Boolean).join(' · ') || undefined : undefined}
      image={image}
      icon={<IconFileVideo size={28} />}
      seconds={state.seconds}
      question={state.asking ? strings.watch.stillThere : undefined}
      onPlay={state.playNow}
      onCancel={state.cancel}
      labels={state.asking ? { playNow: strings.watch.keepWatching, cancel: strings.watch.stop } : { cancel: strings.watch.watchCredits }}
    />
  );
}

/** A series' episodes beside the picture, the season of the one that plays first. */
export function EpisodesPanel({ series, current, onPlay, onClose }: { series: LibSeries; current: LibVideo; onPlay: (episode: LibVideo) => void; onClose: () => void }) {
  const history = useHistory();
  const missing = useMissing();
  const seasons = seasonsOf(series);
  const [season, setSeason] = useState(seasonOf(current));
  const list = useRef<HTMLDivElement>(null);
  const playing = series.episodes.find((e) => hasFile(e, current))?.id ?? current.id;
  useEffect(() => setSeason(seasonOf(current)), [current]);
  useEffect(() => {
    list.current?.querySelector<HTMLElement>(`[data-episode-id="${CSS.escape(playing)}"]`)?.scrollIntoView?.({ block: 'nearest' });
  }, [playing, season]);
  // Opened with a remote or a controller: the focus is on the episode that plays, and the arrows go on from it.
  useEffect(() => {
    if (byRemote()) focusOn(list.current?.querySelector<HTMLElement>(`[data-episode-id="${CSS.escape(playing)}"]`) ?? list.current);
    // Only when the list opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  return (
    <section className="mp-episodes-panel" aria-label={strings.watch.episodes}>
      <PanelHeader
        title={seasons.length > 1 ? strings.watch.episodes : seasonName(season)}
        action={
          <IconButton label={strings.watch.closeEpisodes} surface={2} onClick={onClose}>
            <IconClose size={18} />
          </IconButton>
        }
      />
      {seasons.length > 1 ? (
        <Select value={season} onChange={setSeason} options={seasons.map((s) => ({ value: s, label: seasonName(s) }))} ariaLabel={strings.videos.seasonLabel} />
      ) : undefined}
      <div className="mp-episodes-panel-list" ref={list}>
        {series.episodes
          .filter((e) => seasonOf(e) === season)
          .map((e) => (
            <EpisodeTile
              key={e.id}
              className="mp-episode-in-panel"
              episode={e}
              history={history}
              current={e.id === playing}
              onOpen={() => (e.missing ? missing.find({ path: e.path, name: e.fileName }) : e.id === playing ? onClose() : onPlay(e))}
            />
          ))}
      </div>
    </section>
  );
}

/** A video that ended: the next one, again, and, for a film, others like it. */
export function EndScreen({ video, next, library, onNext, onAgain, onPlay }: {
  video: LibVideo;
  next: LibVideo | null;
  library: Library | null;
  onNext: () => void;
  onAgain: () => void;
  onPlay: (video: LibVideo) => void;
}) {
  const history = useHistory();
  // A film of the library, whichever of its versions played.
  const film = library?.movies.find((m) => hasFile(m, { path: video.path }));
  const info = useTitleInfo('movie', film && !isClip(film) ? film.path : undefined, film);
  const among = [...(info?.inSaga ?? []), ...(info?.similar ?? [])];
  const like = film ? (library?.movies ?? []).filter((m) => m.id !== film.id && !m.missing && filesOf(m).some((f) => among.includes(f.id))) : [];
  // As TMDB orders them: the saga first.
  const place = (m: LibVideo) => Math.min(...filesOf(m).map((f) => among.indexOf(f.id)).filter((i) => i >= 0));
  like.sort((a, b) => place(a) - place(b));
  // With a remote or a controller the first choice has the focus, unless something of the player's still has it.
  const actions = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const focused = document.activeElement;
    if (byRemote() && (!focused || focused === document.body || focused.matches('.mp-video-player'))) focusOn(actions.current);
  }, []);
  return (
    <div className="mp-end">
      <div className="mp-end-actions" ref={actions}>
        {next ? (
          <Button variant="primary" size="lg" icon={<IconPlay />} onClick={onNext}>
            {strings.watch.nextEpisode}
          </Button>
        ) : undefined}
        <Button size="lg" icon={<IconReset />} onClick={onAgain}>
          {strings.watch.again}
        </Button>
      </div>
      {like.length > 0 ? (
        <MediaRow title={strings.videos.similar}>
          {like.slice(0, 12).map((m) => (
            <VideoTile key={m.id} video={m} history={history} onClick={() => onPlay(m)} />
          ))}
        </MediaRow>
      ) : undefined}
    </div>
  );
}
