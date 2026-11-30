import { useEffect, useMemo, useState, type ButtonHTMLAttributes, type ReactNode } from 'react';
import {
  Button, EpisodeCard, IconButton, IconCheck, IconFileVideo, IconInfo, IconMonitor, IconPlay, IconSearch, IconSettings, IconViewList, IconViewTiles,
  IconWarning, ListRow, MediaRow, Menu, PersonCard, Select, TextButton, TitleGrid, TitleHeader, TitleTile, formatBytes, formatDuration, formatTime, formatTimeLeft,
  type TitleTileShape,
} from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { strings } from '../strings';
import { useDark } from '../theme';
import { tier } from './import/filters';
import { progressOf, resumePoint, useHistory, type Play } from './history';
import { DetailsDialog } from './DetailsDialog';
import { usePoster, usePosters, wantFrames, type LibSeries, type LibVersion, type LibVideo } from './library';
import { MarkDialog, SeriesDialog } from './MarkDialog';
import { MatchDialog, type MatchTarget } from './MatchDialog';
import { useMissing } from './missing';
import { lookOk, personInfo, useOnline, useTitleInfo, type Credit, type PersonInfo, type TitleInfo } from './online';
import { usePlayback } from './playback';
import { useRemembered } from './remember';
import { asVersion, isClip, leftOf, nextEpisode, seriesProgress, seriesState, videoName, videoState } from './streaming';

type History = ReadonlyMap<string, Play>;
/** What a tile passes on to its button: a row of Home gives it the tab stop. */
type TileRest = Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'title'>;

/**
 * A film's or a series' title page: Back, then the design system's title header (a backdrop behind the poster, the
 * name and its facts, the synopsis, Play), then what it holds. The pictures and words come from the art and `.nfo`
 * beside the files; a title with no backdrop of its own gets a frame of its video.
 */
function TitlePage({ kind, title, facts, icon, poster, backdrop, overview, rating, match, info, onDetails, edit, play, also, note, onBack, backLabel, children }: {
  kind: string;
  title: string;
  facts: string[];
  icon: ReactNode;
  /** Image hashes from the library's cache. */
  poster?: string | null;
  backdrop?: string | null;
  overview?: string | null;
  /** Out of ten, and whose it is ("IMDb", "TMDB"). */
  rating?: { value: number; source?: string | null } | null;
  /** What "Not the right title?" asks about; its button shows once a TMDB key is saved. */
  match?: MatchTarget & { matched: boolean };
  /** What is known of the title beyond its tile. */
  info?: TitleInfo | null;
  /** Opens the file's name and what is in it. */
  onDetails?: () => void;
  /** What the gear does: says what the file is, or writes about a series. */
  edit?: { label: string; onClick: () => void };
  play: { label: string; icon?: ReactNode; onClick: () => void } | null;
  /** Beside Play: "Start over", which version. */
  also?: ReactNode;
  /** A line over the actions: the file can't be found. */
  note?: string;
  onBack: () => void;
  backLabel: string;
  children?: ReactNode;
}) {
  // The large backdrop stands for TMDB's usual one only: a person's own stays as it is.
  const large = info?.backdrop && info.backdropOf === backdrop ? info.backdrop : backdrop;
  const [image, behindLarge, behindUsual, drawn] = usePosters([poster, large, backdrop, info?.logo]);
  const behind = behindLarge ?? behindUsual;
  // A logo only where it can be seen: a white one needs the dark theme.
  const dark = useDark();
  const logo = info?.logoTone === (dark ? 'dark' : 'light') ? undefined : drawn;
  const online = useOnline();
  const [matching, setMatching] = useState(false);
  const [seen, setSeen] = useState(false);
  const score = rating ? rating.value.toFixed(1) : '';
  const finds = !!match && !!online?.tmdbKey;
  // What can be done about the title itself, in the header's top right corner (ux.md §6).
  const tools =
    isDesktop() && (onDetails || finds || edit) ? (
      <>
        {onDetails ? (
          <IconButton surface="overlay" label={strings.videos.details} onClick={onDetails}>
            <IconInfo size={18} />
          </IconButton>
        ) : undefined}
        {match && finds ? (
          <IconButton surface="overlay" label={match.matched ? strings.match.link : strings.match.linkFind} onClick={() => setMatching(true)}>
            <IconSearch size={18} />
          </IconButton>
        ) : undefined}
        {edit ? (
          <IconButton surface="overlay" label={edit.label} onClick={edit.onClick}>
            <IconSettings size={18} />
          </IconButton>
        ) : undefined}
      </>
    ) : undefined;
  return (
    <div className="mp-page">
      <div>
        <TextButton onClick={onBack} autoFocus>
          {backLabel}
        </TextButton>
      </div>
      <TitleHeader
        overline={kind}
        title={title}
        logo={logo}
        facts={info?.certification ? [...facts.slice(0, 2), info.certification, ...facts.slice(2)] : facts}
        summary={overview ?? undefined}
        rating={rating ? { value: score, source: rating.source ?? undefined, label: strings.videos.ratingLabel(rating.source, score), stars: rating.value / 2 } : undefined}
        poster={image}
        backdrop={behind}
        // With a backdrop and no poster, the picture is the backdrop: no empty poster beside the name.
        icon={behind ? undefined : icon}
        tools={tools}
        toolsLabel={strings.videos.tools}
        actions={
          play ? (
            <>
              <Button variant="primary" size="lg" icon={play.icon ?? <IconPlay />} onClick={play.onClick}>
                {play.label}
              </Button>
              {also}
            </>
          ) : undefined
        }
      >
        {note ? <p className="mp-title-note">{note}</p> : undefined}
        {info ? <Credits info={info} /> : undefined}
      </TitleHeader>
      {match && info?.look && finds ? (
        <LookNote
          reasons={info.reasons}
          onFind={() => setMatching(true)}
          onRight={() => void lookOk(match.kind, match.key).then(() => setSeen(true))}
          hidden={seen}
        />
      ) : undefined}
      {match ? <MatchDialog target={matching ? match : null} onClose={() => setMatching(false)} /> : undefined}
      {children}
    </div>
  );
}

/** Who made it and who plays in it, by name; its tagline over them. */
function Credits({ info }: { info: TitleInfo }) {
  const crew = (jobs: string[]) => [...new Set(info.crew.filter((p) => p.role && jobs.includes(p.role)).map((p) => p.name))].slice(0, 3).join(', ');
  const lines: [string, string][] = [
    [strings.videos.director, crew(['Director'])],
    [strings.videos.creator, crew(['Creator'])],
    [strings.videos.writer, crew(['Screenplay', 'Writer', 'Novel'])],
    [strings.videos.studio, info.studios.slice(0, 2).join(', ')],
  ];
  return (
    <div className="mp-credits">
      {info.tagline ? <p className="mp-tagline">{info.tagline}</p> : undefined}
      <dl>
        {lines
          .filter(([, value]) => value)
          .map(([name, value]) => (
            <div key={name}>
              <dt>{name}</dt>
              <dd>{value}</dd>
            </div>
          ))}
      </dl>
    </div>
  );
}

function CastCard({ person, onOpen, ...rest }: { person: Credit; onOpen: (person: Credit) => void }) {
  const face = usePoster(person.face, 'full');
  return <PersonCard name={person.name} part={person.role ?? undefined} image={face} onClick={() => onOpen(person)} {...rest} />;
}

/** Who plays in a title, as a row of faces. */
function Cast({ info, onOpen }: { info: TitleInfo; onOpen?: (person: Credit) => void }) {
  if (!onOpen || info.cast.length === 0) return null;
  return (
    <MediaRow title={strings.videos.cast} headingLevel={3}>
      {info.cast.slice(0, 16).map((p) => (
        <CastCard key={`${p.id}-${p.role ?? ''}`} person={p} onOpen={onOpen} />
      ))}
    </MediaRow>
  );
}

/** Someone's page: the titles of the library they are in. */
export function PersonPage({ person, films, series, history, onOpenFilm, onOpenSeries, onBack, backLabel }: {
  person: Credit;
  films: LibVideo[];
  series: LibSeries[];
  history: History;
  onOpenFilm: (video: LibVideo) => void;
  onOpenSeries: (series: LibSeries) => void;
  onBack: () => void;
  backLabel: string;
}) {
  const [info, setInfo] = useState<PersonInfo | null>(null);
  useEffect(() => {
    let alive = true;
    void personInfo(person.id).then((i) => alive && setInfo(i), () => {});
    return () => {
      alive = false;
    };
  }, [person.id]);
  const face = usePoster(info?.face ?? person.face, 'full');
  const ids = info?.films ?? [];
  const in_ = films.filter((f) => ids.includes(f.id) || !!f.versions?.some((v) => ids.includes(v.id)));
  const shows = series.filter((s) => s.key && info?.series.includes(s.key));
  return (
    <div className="mp-page">
      <div>
        <TextButton onClick={onBack} autoFocus>
          {backLabel}
        </TextButton>
      </div>
      <div className="mp-person">
        <span className="mp-person-face">{face ? <img src={face} alt="" /> : undefined}</span>
        <div>
          <h2>{person.name}</h2>
          <p>{strings.videos.inLibrary(in_.length + shows.length)}</p>
        </div>
      </div>
      {in_.length > 0 ? (
        <section className="mp-section" aria-label={strings.streaming.kinds.film}>
          <h3 className="mp-heading-sm">{strings.streaming.kinds.film}</h3>
          <VideoGrid videos={in_} history={history} label={strings.streaming.kinds.film} onOpen={onOpenFilm} />
        </section>
      ) : undefined}
      {shows.length > 0 ? (
        <section className="mp-section" aria-label={strings.streaming.kinds.series}>
          <h3 className="mp-heading-sm">{strings.streaming.kinds.series}</h3>
          <SeriesGrid series={shows} history={history} label={strings.streaming.kinds.series} onOpen={onOpenSeries} />
        </section>
      ) : undefined}
    </div>
  );
}

/** An unsure match, said on its own page: why, and the two things to do about it. */
function LookNote({ reasons, hidden, onRight, onFind }: { reasons: string[]; hidden: boolean; onRight: () => void; onFind: () => void }) {
  if (hidden) return null;
  const why = reasons.map((r) => (strings.look.reasons as Record<string, string>)[r]).filter(Boolean).join(', ');
  return (
    <div className="mp-look-note" role="note">
      <IconWarning size={18} />
      <span>{strings.look.unsure(why)}</span>
      <Button size="sm" onClick={onRight}>
        {strings.look.right}
      </Button>
      <Button size="sm" variant="tonal" onClick={onFind}>
        {strings.look.find}
      </Button>
    </div>
  );
}

/** More of the library that belongs with a film: a row of tiles, or nothing. */
function MoreRow({ title, films, history, onOpen }: { title: string; films: LibVideo[]; history: History; onOpen: (video: LibVideo) => void }) {
  if (films.length === 0) return null;
  return (
    <MediaRow title={title} headingLevel={3}>
      {films.map((v) => (
        <VideoTile key={v.id} video={v} history={history} onClick={() => onOpen(v)} />
      ))}
    </MediaRow>
  );
}

/** A video's length as its facts say it: seconds under a minute, otherwise hours and minutes. */
export const lengthOf = (v: LibVideo) => (v.duration ? (v.duration < 60 ? formatTime(v.duration) : formatDuration(v.duration)) : '');

/** A film's facts: year, length, genres, picture. Its file's name only while nothing else says what it is (Details has it). */
function movieFacts(v: LibVideo): string[] {
  const lines = tier(v);
  const known = v.matched || v.overview || v.year;
  return [v.year ? String(v.year) : '', lengthOf(v), (v.genres ?? []).join(', '), lines ? strings.review.lines(lines) : '', v.hdr ?? '', v.channels ?? '', known ? '' : v.fileName].filter(Boolean);
}

/** A version of a film, to choose by: its picture, its cut, its size. */
function versionLabel(v: LibVersion): string {
  const lines = tier(v);
  return [lines ? strings.review.lines(lines) : '', v.hdr ?? '', v.edition ?? '', v.size > 0 ? formatBytes(v.size) : '', v.missing ? strings.missing.short : ''].filter(Boolean).join(' · ') || v.fileName;
}

/** What is left of a video that was started, as a tile or a row says it; empty when it was not. */
export function leftLabel(v: LibVideo, history: History): string {
  if (videoState(v, history) !== 'progress') return '';
  const left = leftOf(v, history);
  return left > 0 ? strings.videos.left(formatTimeLeft(left)) : '';
}

/**
 * A film, a clip or an episode as a tile: its poster (a frame for the `wide` shape), how far it was watched and the
 * mark of one watched to its end. `id` is the tile's own, which the focus returns to after its page closes.
 */
export function VideoTile({ video, history, id, shape = 'poster', title, subtitle, current = false, ...rest }: TileRest & {
  video: LibVideo;
  history: History;
  id?: string;
  shape?: TitleTileShape;
  title?: string;
  subtitle?: string;
  current?: boolean;
}) {
  // A film with no poster of its own shows the middle of its backdrop (a frame of the video) rather than nothing.
  const image = usePoster(shape === 'wide' ? (video.backdrop ?? video.still ?? video.poster) : (video.poster ?? video.backdrop ?? video.still));
  const play = history.get(video.path);
  return (
    <TitleTile
      shape={shape}
      title={title ?? videoName(video)}
      subtitle={subtitle ?? (video.year ? String(video.year) : undefined)}
      image={image}
      icon={<IconFileVideo size={32} />}
      progress={videoState(video, history) === 'progress' ? progressOf(play) : undefined}
      watched={play?.finished ?? false}
      current={current}
      unavailable={video.missing ? strings.missing.short : undefined}
      data-tile-id={id ?? video.id}
      {...rest}
    />
  );
}

/** A series as a tile: its poster, how much of it was watched, and the mark once every episode was. */
export function SeriesTile({ series, history, id, ...rest }: TileRest & { series: LibSeries; history: History; id?: string }) {
  const poster = usePoster(series.poster ?? series.backdrop);
  const state = seriesState(series, history);
  return (
    <TitleTile
      shape="poster"
      title={series.title || strings.videos.unknownSeries}
      subtitle={strings.videos.episodes(series.episodes.length)}
      image={poster}
      icon={<IconMonitor size={32} />}
      progress={state === 'progress' ? seriesProgress(series, history) : undefined}
      watched={state === 'watched'}
      unavailable={series.episodes.every((e) => e.missing) ? strings.missing.short : undefined}
      data-tile-id={id ?? series.id}
      {...rest}
    />
  );
}

/** Films or clips as a grid of posters; one opens on its title page. */
export function VideoGrid({ videos, history, label, onOpen }: { videos: LibVideo[]; history: History; label: string; onOpen: (video: LibVideo) => void }) {
  const playing = usePlayback().video?.id;
  return (
    <TitleGrid shape="poster" aria-label={label}>
      {videos.map((v) => (
        <VideoTile key={v.id} video={v} history={history} current={playing === v.id} onClick={() => onOpen(v)} />
      ))}
    </TitleGrid>
  );
}

/** Series as a grid of posters; one opens on its title page. */
export function SeriesGrid({ series, history, label, onOpen }: { series: LibSeries[]; history: History; label: string; onOpen: (series: LibSeries) => void }) {
  return (
    <TitleGrid shape="poster" aria-label={label}>
      {series.map((s) => (
        <SeriesTile key={s.id} series={s} history={history} onClick={() => onOpen(s)} />
      ))}
    </TitleGrid>
  );
}

/**
 * A film's or a clip's title page. Left part-way, its Play picks up there, with Start over beside it. A film with
 * several files is one title: which of them plays is chosen beside Play.
 */
export function VideoTitle({ video: title, films = [], onOpen, onPerson, backLabel, onBack, onMarked }: {
  video: LibVideo;
  /** The library's films, for what else belongs with this one. */
  films?: LibVideo[];
  onOpen?: (video: LibVideo) => void;
  onPerson?: (person: Credit) => void;
  backLabel: string;
  onBack: () => void;
  /** The file was marked as something: the key of the series it is in now, if any. */
  onMarked?: (seriesKey: string | null) => void;
}) {
  const playback = usePlayback();
  const history = useHistory();
  const missing = useMissing();
  const [asked, setAsked] = useState<string | null>(null);
  const [details, setDetails] = useState(false);
  const [marking, setMarking] = useState(false);
  const versions = title.versions ?? [];
  const version = versions.find((v) => v.path === asked);
  const video = version ? asVersion(title, version) : title;
  const left = resumePoint(history.get(video.path));
  const info = useTitleInfo('movie', title.path, title);
  const among = (ids: string[]) => films.filter((f) => f.id !== title.id && (ids.includes(f.id) || !!f.versions?.some((v) => ids.includes(v.id))));
  // No backdrop yet: one is made from the video, ahead of the rest of the library's.
  const { path, backdrop, missing: gone } = video;
  useEffect(() => {
    if (!backdrop && !gone) wantFrames([path]);
  }, [path, backdrop, gone]);
  return (
    <TitlePage
      kind={isClip(video) ? strings.videos.clip : strings.videos.film}
      title={videoName(video)}
      facts={movieFacts(video)}
      icon={<IconFileVideo size={48} />}
      poster={video.poster}
      backdrop={video.backdrop}
      overview={video.overview}
      rating={video.rating ? { value: video.rating, source: video.ratingSource } : null}
      match={video.missing ? undefined : { kind: 'movie', key: video.path, name: videoName(video), year: video.year, matched: !!video.matched }}
      play={
        video.missing
          ? { label: strings.missing.find, icon: <IconSearch />, onClick: () => missing.find({ path: video.path, name: videoName(video) }) }
          : { label: left > 0 ? strings.videos.resume(formatTime(left)) : strings.videos.play, onClick: () => playback.playVideo(video) }
      }
      also={
        <>
          {!video.missing && left > 0 ? (
            <Button size="lg" onClick={() => playback.playVideo(video, { fromStart: true })}>
              {strings.videos.startOver}
            </Button>
          ) : undefined}
          {versions.length > 1 ? (
            <div className="mp-version-pick">
              <Select
                value={video.path}
                onChange={setAsked}
                options={versions.map((v) => ({ value: v.path, label: versionLabel(v) }))}
                ariaLabel={strings.videos.versions(versions.length)}
              />
            </div>
          ) : undefined}
        </>
      }
      note={video.missing ? strings.missing.short : undefined}
      info={info}
      onDetails={() => setDetails(true)}
      edit={{ label: strings.mark.title, onClick: () => setMarking(true) }}
      onBack={onBack}
      backLabel={backLabel}
    >
      <DetailsDialog video={details ? video : null} onClose={() => setDetails(false)} />
      <MarkDialog video={marking ? video : null} onClose={() => setMarking(false)} onDone={onMarked} />
      {info && onOpen ? (
        <>
          <Cast info={info} onOpen={onPerson} />
          <MoreRow title={info.collection ?? ''} films={among(info.inCollection)} history={history} onOpen={onOpen} />
          <MoreRow title={strings.videos.similar} films={among(info.similar)} history={history} onOpen={onOpen} />
        </>
      ) : undefined}
    </TitlePage>
  );
}

/** One episode as a card of the row: its picture (a frame of the video), number, name, length and how far it was watched. */
function EpisodeTile({ episode, history, current, onOpen, ...rest }: TileRest & { episode: LibVideo; history: History; current: boolean; onOpen: () => void }) {
  const image = usePoster(episode.still ?? episode.backdrop);
  const play = history.get(episode.path);
  const number = strings.videos.episodeNumber(episode.episode, episode.lastEpisode);
  return (
    <EpisodeCard
      title={episode.episodeTitle || number}
      overline={episode.episodeTitle ? number : undefined}
      length={lengthOf(episode) || undefined}
      summary={episode.overview ?? undefined}
      image={image}
      icon={<IconFileVideo size={28} />}
      progress={videoState(episode, history) === 'progress' ? progressOf(play) : undefined}
      watched={play?.finished ?? false}
      current={current}
      unavailable={episode.missing ? strings.missing.short : undefined}
      data-episode-id={episode.id}
      onClick={onOpen}
      {...rest}
    />
  );
}

type EpisodeView = 'list' | 'row';

/** Episodes with no season (most anime releases) are listed under this one. */
const NO_SEASON = -1;
const seasonOf = (e: LibVideo) => e.season ?? NO_SEASON;
const seasonName = (s: number) => strings.videos.season(s === NO_SEASON ? null : s);

/** A series' seasons in order. */
function seasonsOf(series: LibSeries): number[] {
  return [...new Set(series.episodes.map(seasonOf))].sort((a, b) => a - b);
}

/**
 * A series' title page: its seasons and episodes, each with what was watched of it. Once the series was started,
 * Play goes on with it (the episode left part-way, or the next one) and the page opens on that episode's season.
 */
export function SeriesTitle({ series, backLabel, onBack, onPerson }: { series: LibSeries; backLabel: string; onBack: () => void; onPerson?: (person: Credit) => void }) {
  const playback = usePlayback();
  const history = useHistory();
  const missing = useMissing();
  const [editing, setEditing] = useState(false);
  /** An episode whose file's details are shown, or that is being marked as something else. */
  const [asking, setAsking] = useState<{ about: 'details' | 'mark'; episode: LibVideo } | null>(null);
  const info = useTitleInfo('show', series.key, series);
  const seasons = useMemo(() => seasonsOf(series), [series]);
  const started = seriesState(series, history) !== 'unwatched';
  const next = started ? nextEpisode(series, history) : null;
  // Specials (season 0) are listed but a series opens on its first real season, or on the one it goes on with.
  const [pickedSeason, setSeason] = useState(() => (next ? seasonOf(next) : (seasons.find((s) => s > 0) ?? seasons[0] ?? NO_SEASON)));
  // An episode that was the only one of its season may be marked as something else: the season is gone then.
  const season = seasons.includes(pickedSeason) ? pickedSeason : (seasons.find((s) => s > 0) ?? seasons[0] ?? NO_SEASON);
  const episodes = series.episodes.filter((e) => seasonOf(e) === season);
  const first: LibVideo | undefined = next ?? episodes.find((e) => !e.missing);
  const resumes = !!first && resumePoint(history.get(first.path)) > 0;
  const realSeasons = seasons.filter((s) => s > 0).length;
  const [view, setView] = useRemembered<EpisodeView>('pastelmedia_episode_view', 'list', (v) => v === 'list' || v === 'row');
  // In the row, the episode the series goes on with is brought into view.
  const goesOn = next?.id;
  useEffect(() => {
    if (view !== 'row' || !goesOn) return;
    const card = document.querySelector<HTMLElement>(`[data-episode-id="${CSS.escape(goesOn)}"]`);
    card?.scrollIntoView?.({ inline: 'start', block: 'nearest' });
  }, [view, goesOn, season]);
  const open = (e: LibVideo) => (e.missing ? missing.find({ path: e.path, name: e.fileName }) : playback.playVideo(e));
  // The pictures the season shown lacks (and the series' backdrop) are made first, from the episodes themselves.
  const lacking = episodes.filter((e) => !e.still && !e.missing).map((e) => e.path).join('\n');
  const anyEpisode = episodes.find((e) => !e.missing)?.path ?? '';
  const { key: showKey, backdrop: showBackdrop } = series;
  useEffect(() => {
    const paths = lacking ? lacking.split('\n') : [];
    if (!showBackdrop && showKey && anyEpisode) wantFrames(paths.length > 0 ? paths : [anyEpisode], showKey);
    else wantFrames(paths);
  }, [lacking, anyEpisode, showKey, showBackdrop]);
  return (
    <TitlePage
      kind={strings.videos.series}
      title={series.title || strings.videos.unknownSeries}
      facts={[
        series.year ? String(series.year) : '',
        realSeasons > 1 ? strings.videos.seasons(realSeasons) : '',
        strings.videos.episodes(series.episodes.length),
        (series.genres ?? []).join(', '),
      ].filter(Boolean)}
      icon={<IconMonitor size={48} />}
      poster={series.poster}
      backdrop={series.backdrop}
      overview={series.overview}
      rating={series.rating ? { value: series.rating, source: series.ratingSource } : null}
      match={series.key ? { kind: 'show', key: series.key, name: series.title, year: series.year, matched: !!series.matched } : undefined}
      play={
        first
          ? { label: (resumes ? strings.videos.resumeFrom : strings.videos.playFrom)(first.season, first.episode), onClick: () => playback.playVideo(first) }
          : null
      }
      info={info}
      edit={series.key ? { label: strings.mark.editSeries, onClick: () => setEditing(true) } : undefined}
      onBack={onBack}
      backLabel={backLabel}
    >
      {/* The row names its own region; the list is named here. */}
      <section className="mp-episodes-section" aria-label={view === 'list' ? seasonName(season) : undefined}>
        <div className="mp-season-line">
          {seasons.length > 1 ? (
            <div className="mp-season-pick">
              <Select
                value={season}
                onChange={setSeason}
                options={seasons.map((s) => ({ value: s, label: seasonName(s) }))}
                ariaLabel={strings.videos.seasonLabel}
              />
            </div>
          ) : view === 'list' ? (
            <h3 className="mp-heading-sm">{seasonName(season)}</h3>
          ) : undefined}
          <div className="mp-episode-views" role="group" aria-label={strings.videos.episodeViews}>
            <IconButton label={strings.videos.viewList} pressed={view === 'list'} surface={0} onClick={() => setView('list')}>
              <IconViewList size={18} />
            </IconButton>
            <IconButton label={strings.videos.viewRow} pressed={view === 'row'} surface={0} onClick={() => setView('row')}>
              <IconViewTiles size={18} />
            </IconButton>
          </div>
        </div>
        {view === 'row' ? (
          <MediaRow title={seasonName(season)} headingLevel={3}>
            {episodes.map((e) => (
              <EpisodeTile key={e.id} episode={e} history={history} current={playback.video?.id === e.id} onOpen={() => open(e)} />
            ))}
          </MediaRow>
        ) : (
        <div role="list" className="mp-episodes">
          {episodes.map((e) => {
            const watched = videoState(e, history) === 'watched';
            return (
              <div role="listitem" key={e.id} className="mp-episode-row">
                <ListRow
                  className={e.missing ? 'is-missing' : undefined}
                  icon={e.missing ? <IconWarning size={18} /> : watched ? <IconCheck size={18} /> : <IconPlay size={18} />}
                  title={strings.videos.episodeRow(e.episode, e.episodeTitle, e.lastEpisode)}
                  description={[lengthOf(e), e.missing ? strings.missing.short : watched ? strings.videos.watched : leftLabel(e, history), e.episode == null ? e.fileName : '']
                    .filter(Boolean)
                    .join(' · ')}
                  aria-current={playback.video?.id === e.id ? 'true' : undefined}
                  onClick={() => open(e)}
                />
                {isDesktop() ? (
                  <Menu
                    align="end"
                    ariaLabel={strings.videos.episodeMenu(strings.videos.episodeRow(e.episode, e.episodeTitle))}
                    items={[
                      { key: 'details', label: strings.videos.details, icon: <IconInfo size={16} />, onSelect: () => setAsking({ about: 'details', episode: e }) },
                      { key: 'mark', label: strings.mark.title, icon: <IconSettings size={16} />, onSelect: () => setAsking({ about: 'mark', episode: e }) },
                    ]}
                  />
                ) : undefined}
              </div>
            );
          })}
        </div>
        )}
      </section>
      {info ? <Cast info={info} onOpen={onPerson} /> : undefined}
      <SeriesDialog series={editing ? series : null} onClose={() => setEditing(false)} />
      <DetailsDialog video={asking?.about === 'details' ? asking.episode : null} onClose={() => setAsking(null)} />
      <MarkDialog video={asking?.about === 'mark' ? asking.episode : null} series={series} onClose={() => setAsking(null)} />
    </TitlePage>
  );
}
