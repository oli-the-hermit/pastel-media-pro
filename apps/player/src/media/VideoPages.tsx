import { memo, useEffect, useMemo, useRef, useState, type ButtonHTMLAttributes, type ReactNode } from 'react';
import {
  Breadcrumb, Button, EpisodeCard, IconBookmark, IconButton, IconCheck, IconCopy, IconExternal, IconFileVideo, IconInfo, IconMonitor, IconPlay, IconPlaylistAdd, IconSearch, IconSettings,
  IconEdit, IconFileImage, IconLayers, IconRefresh, IconTag, IconTrash, IconViewList, IconViewTiles, IconWarning, iconButtonClass, ListRow, MediaBadge, MediaRow, Menu, Notice, PersonCard, Select, TextButton, TitleGrid, TitleHeader, TitleTile, formatBytes, formatDuration, formatTime, formatTimeLeft,
  type MenuItem, type TitleTileShape,
} from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { strings } from '../strings';
import { useDark } from '../theme';
import { byRemote, useBigPicture } from '../shell/bigPicture';
import { useNotify } from '../shell/notify';
import { useFocuses } from './focus';
import { markPlays, progressOf, resumePoint, useHistory, type Play } from './history';
import { copyPaths, filesOf, partsOf, playFor } from './parts';
import { useWake } from './wake';
import { QuickMenu, QuickPlay, type OpenAt, type QuickTitle } from './TileQuick';
import { EditDialog, type EditTab, type EditTarget } from './EditDialog';
import { usePoster, usePosters, wantFrames, type LibSeries, type LibVersion, type LibVideo } from './library';
import { MatchDialog, type MatchTarget } from './MatchDialog';
import { PageNav } from './PageNav';
import type { OrgTitle } from './organise';
import { useNsfwItem } from './nsfwMenu';
import { OrganisedChips, useOrganiseDialogs } from './OrganiseDialogs';
import type { Selecting } from './Selecting';
import { PicturesDialog } from './PicturesDialog';
import { useMissing } from './missing';
import { lookOk, refreshTitle, useOnline, useTitleInfo, type Credit, type TitleInfo } from './online';
import { openClipPage, setExtra } from './corrections';
import { usePlayback } from './playback';
import { languagesOf, quality, versionText } from './quality';
import { useRemembered } from './remember';
import { useLatest } from './steady';
import { filmSaved, isSaved, saveFilm, seriesKey, setSaved, useSaved } from './saved';
import { RemoveTitle } from './removing';
import { DoubtNote } from './VersionsDialog';
import { itemOfFilm, itemOfSeries, type WatchItem } from './watchlists';
import { useWatchlistItems } from './WatchlistActions';
import { asVersion, categoriesIn, categoryName, genresOf, isClip, isVertical, leftOf, nextEpisode, sagasOf, seriesProgress, seriesState, videoName, videoState } from './streaming';
import type { ShelfLink } from './useTitles';

type History = ReadonlyMap<string, Play>;
/** What a tile passes on to its button: a row of Home gives it the tab stop. */
type TileRest = Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'title'>;

/**
 * A film's or a series' title page: Back, then the design system's title header (a backdrop behind the poster, the
 * name and its facts, the synopsis, Play), then what it holds. The pictures and words come from the art and `.nfo`
 * beside the files; a title with no backdrop of its own gets a frame of its video.
 */
export function TitlePage({ kind, title, named, path, facts, badges, languages, keep, icon, poster, backdrop, overview, rating, match, info, onPerson, gear, organised, onLabel, onCollection, play, also, note, notice, onRemove, onBack, backLabel, children }: {
  kind: string;
  title: string;
  /** The name is the person's own (Edit details): TMDB's drawing of the name it had is not shown in its place. */
  named?: boolean;
  /** Where it belongs, as links under its name: its section, its category, its saga. */
  path?: ReactNode;
  facts: string[];
  /** After the facts: the picture, HDR, the sound. */
  badges?: string[];
  /** What it can be heard and read in. */
  languages?: { audio: string[]; subtitles: string[] };
  /** What a person can do with it in their Library. */
  keep?: { watched: boolean; onWatched: () => void; saved?: boolean; onSave?: () => void; item?: WatchItem };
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
  /** Opens someone's page. */
  onPerson?: (person: Credit) => void;
  /** What the gear's menu holds, in ux.md's order: Files, File info, Edit details, Choose pictures. Labels, collections and Refresh join them here. */
  gear?: MenuItem[];
  /** The title as its labels and collections know it: they show under the header, and the gear's menu opens their pickers. */
  organised?: OrgTitle;
  /** Opens the page of one of its labels, and of one of its collections. */
  onLabel?: (name: string) => void;
  onCollection?: (id: number) => void;
  play: { label: string; icon?: ReactNode; onClick: () => void } | null;
  /** Beside Play: "Start over", which version. */
  also?: ReactNode;
  /** A line over the actions: the file can't be found. */
  note?: string;
  /** Something about the title that wants an answer, under its header. */
  notice?: ReactNode;
  /** Remove from the library: the last thing in the gear's menu, after a line. */
  onRemove?: () => void;
  onBack: () => void;
  backLabel: string;
  children?: ReactNode;
}) {
  // What was in use when the page opened: a remote or a controller, or a keyboard and a mouse.
  const [remote] = useState(byRemote);
  // The large backdrop stands for TMDB's usual one only: a person's own stays as it is.
  const large = info?.backdrop && info.backdropOf === backdrop ? info.backdrop : backdrop;
  const [image, behindLarge, behindUsual, drawn] = usePosters([poster, large, backdrop, info?.logo]);
  const behind = behindLarge ?? behindUsual;
  const [focus] = useFocuses([behindLarge ? large : behindUsual ? backdrop : null]);
  const lists = useWatchlistItems();
  // A logo only where it can be seen: a white one needs the dark theme. One the person picked always shows: where
  // its tone would not read, with its light and dark turned over.
  const dark = useDark();
  const unseen = info?.logoTone === (dark ? 'dark' : 'light');
  const logo = info?.logoOwn ? drawn : named || unseen ? undefined : drawn;
  const logoInverted = !!info?.logoOwn && unseen;
  const online = useOnline();
  const notify = useNotify();
  const [matching, setMatching] = useState(false);
  const [seen, setSeen] = useState(false);
  const score = rating ? rating.value.toFixed(1) : '';
  const finds = !!match && !!online?.tmdbKey;
  // TMDB is asked again about a title it knows: what the person wrote or picked themselves stays as it is.
  const refresh: MenuItem[] =
    match?.matched && finds
      ? [{ key: 'refresh', label: strings.edit.refresh, icon: <IconRefresh size={16} />, onSelect: () => void refreshTitle(match.kind, match.key).then(() => notify(strings.edit.refreshing, 'info'), (e) => notify(strings.match.failed(String(e)), 'error')) }]
      : [];
  const organise = useOrganiseDialogs();
  const nsfw = useNsfwItem();
  const own: MenuItem[] = organised
    ? [
        { key: 'labels', label: strings.organise.labelsMenu, icon: <IconTag size={16} />, onSelect: () => organise.labels([organised]) },
        { key: 'collections', label: strings.organise.collectionsMenu, icon: <IconLayers size={16} />, onSelect: () => organise.collections([organised]) },
        ...[nsfw(organised, title)].filter((item): item is MenuItem => !!item),
      ]
    : [];
  // After Choose pictures, before what changes what the title is.
  const after = (gear ?? []).findIndex((g) => g.key === 'pictures') + 1;
  const last: MenuItem[] = onRemove ? [{ key: 'remove-line', divider: true }, { key: 'remove', label: strings.removed.menu, icon: <IconTrash size={16} />, danger: true, onSelect: onRemove }] : [];
  const menu = [...(gear ?? []).slice(0, after), ...own, ...(gear ?? []).slice(after), ...refresh, ...last];
  // What can be done about the title itself, in the header's top right corner (ux.md §6): its files and what is
  // read from them are tabs of Edit details, reached from the gear (revision 2026-12-12, night).
  const tools =
    keep || (isDesktop() && (finds || menu.length > 0)) ? (
      <>
        {keep ? (
          <>
            <IconButton surface="overlay" label={keep.watched ? strings.mine.markUnwatched : strings.mine.markWatched} pressed={keep.watched} onClick={keep.onWatched}>
              <IconCheck size={18} />
            </IconButton>
            {keep.onSave ? (
              <IconButton surface="overlay" label={keep.saved ? strings.mine.unsave : strings.mine.save} pressed={!!keep.saved} onClick={keep.onSave}>
                <IconBookmark size={18} />
              </IconButton>
            ) : undefined}
            {keep.item ? (
              <Menu
                align="end"
                ariaLabel={strings.watchlists.addTo}
                items={lists(keep.item)}
                trigger={<IconPlaylistAdd size={18} />}
                triggerClassName={iconButtonClass({ surface: 'overlay' })}
                surface="overlay"
              />
            ) : undefined}
          </>
        ) : undefined}
        {isDesktop() && match && finds ? (
          <IconButton surface="overlay" label={match.matched ? strings.match.link : strings.match.linkFind} onClick={() => setMatching(true)}>
            <IconSearch size={18} />
          </IconButton>
        ) : undefined}
        {isDesktop() && menu.length > 0 ? (
          <Menu align="end" ariaLabel={strings.edit.menu} items={menu} trigger={<IconSettings size={18} />} triggerClassName={iconButtonClass({ surface: 'overlay' })} surface="overlay" />
        ) : undefined}
      </>
    ) : undefined;
  // With a remote or a controller the page opens with the focus on Play: the way back is one press up.
  const toPlay = remote && !!play;
  return (
    <div className="mp-page">
      <PageNav backLabel={backLabel} onBack={onBack} autoFocus={!toPlay} />
      <TitleHeader
        className="mp-title-header"
        overline={kind}
        title={title}
        path={path}
        logo={logo}
        logoInverted={logoInverted}
        facts={facts}
        badges={[info?.certification ?? '', ...(badges ?? [])].filter(Boolean)}
        summary={overview ?? undefined}
        rating={rating ? { value: score, source: rating.source ?? undefined, label: strings.videos.ratingLabel(rating.source, score), stars: rating.value / 2 } : undefined}
        poster={image}
        backdrop={behind}
        backdropFocus={focus}
        // With a backdrop and no poster, the picture is the backdrop: no empty poster beside the name.
        icon={behind ? undefined : icon}
        aside={
          (info && (info.tagline || originalOf(info, title) || info.crew.length > 0 || info.studios.length > 0)) || (languages && languages.audio.length + languages.subtitles.length > 0) ? (
            <Credits info={info ?? null} title={title} languages={languages} onPerson={onPerson} />
          ) : undefined
        }
        tools={tools}
        toolsLabel={strings.videos.tools}
        actions={
          play ? (
            <>
              <Button variant="primary" size="lg" icon={play.icon ?? <IconPlay />} onClick={play.onClick} autoFocus={toPlay}>
                {play.label}
              </Button>
              {also}
            </>
          ) : undefined
        }
      >
        {note ? <p className="mp-title-note">{note}</p> : undefined}
      </TitleHeader>
      {notice}
      {match && info?.look && finds ? (
        <LookNote
          reasons={info.reasons}
          onFind={() => setMatching(true)}
          onRight={() => void lookOk(match.kind, match.key).then(() => setSeen(true))}
          hidden={seen}
        />
      ) : undefined}
      {match ? <MatchDialog target={matching ? match : null} onClose={() => setMatching(false)} /> : undefined}
      {organised ? <OrganisedChips title={organised} onLabel={onLabel} onCollection={onCollection} /> : undefined}
      {children}
    </div>
  );
}

/** Languages as a line of text: the first few, and how many more. */
function languageLine(names: string[]): string {
  const FEW = 6;
  return names.length > FEW + 1 ? `${names.slice(0, FEW).join(', ')} ${strings.videos.andMore(names.length - FEW)}` : names.join(', ');
}

/** A title's original name, when it is another than the one it is shown by. */
const originalOf = (info: TitleInfo | null | undefined, title: string) => (info?.originalTitle && info.originalTitle.trim().toLocaleLowerCase() !== title.trim().toLocaleLowerCase() ? info.originalTitle : '');

/** Who made it, by name, each to open, and what it can be heard and read in; its tagline and its original name over them. */
function Credits({ info, title, languages, onPerson }: { info: TitleInfo | null; title: string; languages?: { audio: string[]; subtitles: string[] }; onPerson?: (person: Credit) => void }) {
  const crew = (jobs: string[]) => (info?.crew ?? []).filter((p, i, all) => !!p.role && jobs.includes(p.role) && all.findIndex((x) => x.id === p.id && !!x.role && jobs.includes(x.role)) === i).slice(0, 3);
  const lines: [string, Credit[]][] = [
    [strings.videos.director, crew(['Director'])],
    [strings.videos.creator, crew(['Creator'])],
    [strings.videos.writer, crew(['Screenplay', 'Writer', 'Novel'])],
    [strings.videos.composer, crew(['Original Music Composer']).slice(0, 1)],
  ];
  const texts: [string, string][] = [
    [strings.edit.fields.original_title, originalOf(info, title)],
    [strings.videos.studio, (info?.studios ?? []).slice(0, 2).join(', ')],
    [strings.details.audio, languageLine(languages?.audio ?? [])],
    [strings.details.subtitles, languageLine(languages?.subtitles ?? [])],
  ];
  return (
    <div className="mp-credits">
      {info?.tagline ? <p className="mp-tagline">{info.tagline}</p> : undefined}
      <dl>
        {lines
          .filter(([, people]) => people.length > 0)
          .map(([name, people]) => (
            <div key={name}>
              <dt>{name}</dt>
              {people.map((p) => (
                <dd key={p.id} className={onPerson ? 'is-link' : undefined}>
                  {onPerson ? (
                    <TextButton surface={0} onClick={() => onPerson(p)}>
                      {p.name}
                    </TextButton>
                  ) : (
                    p.name
                  )}
                </dd>
              ))}
            </div>
          ))}
        {texts
          .filter(([, text]) => text)
          .map(([name, text]) => (
            <div key={name}>
              <dt>{name}</dt>
              <dd>{text}</dd>
            </div>
          ))}
      </dl>
    </div>
  );
}

export function CastCard({ person, onOpen, ...rest }: { person: Credit; onOpen: (person: Credit) => void }) {
  const face = usePoster(person.face, 'full');
  return <PersonCard name={person.name} part={person.role ?? undefined} image={face} data-tile-id={`person:${person.id}`} onClick={() => onOpen(person)} {...rest} />;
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

/** An unsure match, said on its own page: why, and the two things to do about it. */
function LookNote({ reasons, hidden, onRight, onFind }: { reasons: string[]; hidden: boolean; onRight: () => void; onFind: () => void }) {
  if (hidden) return null;
  const why = reasons.map((r) => (strings.look.reasons as Record<string, string>)[r]).filter(Boolean).join(', ');
  return (
    <Notice
      tone="warning"
      actions={
        <>
          <Button size="sm" onClick={onRight}>
            {strings.look.right}
          </Button>
          <Button size="sm" variant="tonal" onClick={onFind}>
            {strings.look.find}
          </Button>
        </>
      }
    >
      {strings.look.unsure(why)}
    </Notice>
  );
}

/** More of the library that belongs with a film: a row of tiles, or nothing. */
function MoreRow({ title, films, history, onOpen, onSeeAll }: { title: string; films: LibVideo[]; history: History; onOpen: (video: LibVideo) => void; onSeeAll?: () => void }) {
  if (films.length === 0) return null;
  return (
    <MediaRow title={title} headingLevel={3} onSeeAll={onSeeAll}>
      {films.map((v) => (
        <VideoTile key={v.id} video={v} history={history} quick onClick={() => onOpen(v)} />
      ))}
    </MediaRow>
  );
}

/** A video's length as its facts say it: seconds under a minute, otherwise hours and minutes. */
export const lengthOf = (v: LibVideo) => (v.duration ? (v.duration < 60 ? formatTime(v.duration) : formatDuration(v.duration)) : '');

/** A film's facts: year, length, genres. Its file's name only while nothing else says what it is (Details has it). */
function movieFacts(v: LibVideo): string[] {
  const known = v.matched || v.overview || v.year;
  const parts = partsOf(v);
  // A downloaded video: who put it online, and the day, in place of the year alone.
  const when = v.uploaded ? strings.clips.uploaded(v.uploaded) : v.year ? String(v.year) : '';
  return [v.channel ?? '', when, lengthOf(v), parts ? strings.videos.parts(parts.length) : '', genresOf(v).join(', '), known ? '' : v.fileName].filter(Boolean);
}

/** What a film or a clip is called over its name: a clip by its kind, when it has one. */
const kindName = (v: LibVideo) => (isClip(v) ? (v.clipKind ? strings.clips.one[v.clipKind] : strings.videos.clip) : strings.videos.film);

const shortDay = (d: Date) => (Number.isNaN(d.getTime()) ? '' : d.toLocaleDateString(undefined, { dateStyle: 'medium' }));
/** A clip's day: the one it was put online, else its file's own, else its year. */
export const clipDay = (v: LibVideo) =>
  (v.uploaded ? shortDay(new Date(`${v.uploaded}T00:00:00`)) || v.uploaded : '') || (v.modified ? shortDay(new Date(v.modified * 1000)) : '') || (v.year ? String(v.year) : '');
/** A clip's length as a clock says it ("3:35"): at its picture's corner. */
export const clipLength = (v: LibVideo) => (v.duration ? formatTime(v.duration) : '');
/** A clip's second line inside its picture: its length, its day, and who put it online. Any of them may be missing. */
export const clipLine = (v: LibVideo) => [clipLength(v), clipDay(v), v.artist ?? v.channel ?? ''].filter(Boolean).join(' · ') || undefined;

/**
 * One of a film's extras as a wide tile: a click plays it. Its menu takes it back to the Clips shelf, for a file that
 * was taken for an extra and is none.
 */
function ExtraTile({ extra, history }: { extra: LibVideo; history: History }) {
  const playback = usePlayback();
  const notify = useNotify();
  const name = videoName(extra);
  const not = () => void setExtra(extra.path, null).then(() => notify(strings.clips.notExtraDone(name), 'info'), (e) => notify(strings.playlists.failed(String(e)), 'error'));
  return (
    <VideoTile
      shape="wide"
      video={extra}
      history={history}
      id={`extra:${extra.id}`}
      subtitle={[strings.clips.extra[extra.extraKind ?? 'other'], lengthOf(extra)].filter(Boolean).join(' · ')}
      menu={
        <Menu
          align="end"
          ariaLabel={strings.clips.extraMenu(name)}
          triggerSize="sm"
          triggerSurface="overlay"
          items={[
            { key: 'play', label: strings.videos.play, icon: <IconPlay size={16} />, onSelect: () => playback.playVideo(extra) },
            { key: 'not', label: strings.clips.notExtra, onSelect: not },
          ]}
        />
      }
      onClick={() => playback.playVideo(extra)}
    />
  );
}

/** A film's picture and sound, as badges. */
export const movieBadges = (v: LibVideo): string[] => [quality(v)?.short ?? '', v.hdr ?? '', v.channels ?? ''].filter(Boolean);

/** A version of a film or of an episode, to choose by: its badge, what the person calls it (or its lines and cut), its size. */
export function versionOption(v: LibVersion) {
  const badge = quality(v);
  const text = v.label || versionText(v);
  return {
    value: v.path,
    label: (
      <span className="mp-version">
        {badge ? <MediaBadge title={badge.name}>{badge.short}</MediaBadge> : undefined}
        <span>{text}</span>
      </span>
    ),
    searchText: text,
    meta: [v.size > 0 ? formatBytes(v.size) : '', v.missing ? strings.missing.short : ''].filter(Boolean).join(' · ') || undefined,
  };
}

/** Watched and saved, as a title's page offers them, with a word when it could not be kept. */
export function useTrying(): (work: Promise<void>) => void {
  const notify = useNotify();
  return (work) => void work.catch((e) => notify(strings.playlists.failed(String(e)), 'error'));
}

/** What is left of a video that was started, as a tile or a row says it; empty when it was not. */
export function leftLabel(v: LibVideo, history: History): string {
  if (videoState(v, history) !== 'progress') return '';
  const left = leftOf(v, history);
  return left > 0 ? strings.videos.left(formatTimeLeft(left)) : '';
}

/**
 * What a tile offers over its picture: Play and a menu (ux.md §6). `series` says an episode's tile stands for its
 * series (the one it goes on with): saving and watchlists are the series', Play and "Mark as watched" that episode's.
 * On a tile that plays when clicked (Continue watching), `onOpen` adds "Open its page" and `onHide` "Remove from
 * Continue watching".
 */
export type Quick = boolean | { onOpen?: () => void; onHide?: () => void; series?: LibSeries };

/**
 * A tile's quick actions: Play over the picture and a menu at its corner, which a right-click opens too. They are
 * made once the pointer or the focus reaches the tile, so a shelf of a thousand tiles draws none of them.
 */
function useQuick(title: QuickTitle, history: History, quick: Quick | undefined, playable: boolean) {
  const [reached, setReached] = useState(false);
  const openAt: OpenAt = useRef(null);
  if (!quick || !playable) return {};
  const reach = () => setReached(true);
  return {
    action: reached ? <QuickPlay title={title} history={history} /> : <></>,
    menu: reached ? <QuickMenu title={title} history={history} onOpen={typeof quick === 'object' ? quick.onOpen : undefined} onHide={typeof quick === 'object' ? quick.onHide : undefined} openAt={openAt} /> : <></>,
    onPointerEnter: reach,
    onFocus: reach,
    onContextMenu: (e: React.MouseEvent) => openAt.current?.(e),
  };
}

/**
 * A film, a clip or an episode as a tile: its poster (a frame for the `wide` and `tall` shapes), how far it was watched and the
 * mark of one watched to its end. `id` is the tile's own, which the focus returns to after its page closes.
 * `quick` gives it its quick actions: for a film or a clip, not for an episode.
 */
export function VideoTile({ video, history, id, shape = 'poster', title, subtitle, current = false, quick, selected, menu, inside = false, ...rest }: TileRest & {
  video: LibVideo;
  history: History;
  id?: string;
  shape?: TitleTileShape;
  title?: string;
  subtitle?: string;
  current?: boolean;
  quick?: Quick;
  /** While several titles are chosen: whether this one is ticked. */
  selected?: boolean;
  /** A menu of its own at the picture's corner, in place of the quick actions. */
  menu?: ReactNode;
  /** A clip in its grid: the tile is its picture, with its length at the corner and its name and facts inside, on hover and focus. */
  inside?: boolean;
}) {
  // A film with no poster of its own shows the middle of its backdrop (a frame of the video) rather than nothing.
  const image = usePoster(shape === 'wide' || shape === 'tall' ? (video.backdrop ?? video.still ?? video.poster) : (video.poster ?? video.backdrop ?? video.still));
  const play = playFor(video, history);
  const over = useQuick(typeof quick === 'object' && quick.series ? { series: quick.series, episode: video } : { video }, history, quick, !video.missing);
  return (
    <TitleTile
      {...over}
      {...(menu ? { menu } : {})}
      shape={shape}
      captions={inside ? 'inside' : 'under'}
      badge={inside ? clipLength(video) || undefined : undefined}
      title={title ?? videoName(video)}
      subtitle={subtitle ?? (video.year ? String(video.year) : undefined)}
      image={image}
      icon={<IconFileVideo size={32} />}
      progress={videoState(video, history) === 'progress' ? progressOf(play) : undefined}
      watched={play?.finished ?? false}
      current={current}
      selected={selected}
      unavailable={video.missing ? strings.missing.short : undefined}
      data-tile-id={id ?? video.id}
      {...rest}
    />
  );
}

/** A series as a tile: its poster, how much of it was watched, and the mark once every episode was. */
export function SeriesTile({ series, history, id, quick, selected, ...rest }: TileRest & { series: LibSeries; history: History; id?: string; quick?: Quick; selected?: boolean }) {
  const poster = usePoster(series.poster ?? series.backdrop);
  const state = seriesState(series, history);
  const over = useQuick({ series }, history, quick, series.episodes.some((e) => !e.missing));
  return (
    <TitleTile
      {...over}
      shape="poster"
      title={series.title || strings.videos.unknownSeries}
      subtitle={strings.videos.episodes(series.episodes.length)}
      image={poster}
      icon={<IconMonitor size={32} />}
      progress={state === 'progress' ? seriesProgress(series, history) : undefined}
      watched={state === 'watched'}
      selected={selected}
      unavailable={series.episodes.every((e) => e.missing) ? strings.missing.short : undefined}
      data-tile-id={id ?? series.id}
      {...rest}
    />
  );
}

/** The files whose watch records a title's tile shows: its own, and those of its versions and parts. */
const watchPaths = (v: LibVideo): string[] => [v.path, ...filesOf(v).map((f) => f.path)];
/** What was watched of these files is the same in both. */
const sameWatch = (paths: string[], a: History, b: History) => a === b || paths.every((p) => a.get(p) === b.get(p));

/**
 * A grid's tile of a film or a clip, drawn again only for what it shows: its own title (the library keeps a title
 * that did not change as the object it was, `keepSame`), what was watched of its own files, and how the grid shows
 * it. A frame made for another video, or another title played, leaves it alone: a grid of 1,500 redraws one tile.
 */
const GridVideo = memo(
  function GridVideo({ video, history, shape, current, picking, selected, onPress, onPage }: {
    video: LibVideo;
    history: History;
    shape: 'poster' | 'wide' | 'tall';
    current: boolean;
    picking: boolean;
    selected: boolean | undefined;
    /** Never changes (`useLatest`). */
    onPress: (video: LibVideo, range: boolean) => void;
    /** Never changes either: the way to the video's page, in its menu, when a click does something else. */
    onPage?: (video: LibVideo) => void;
  }) {
    return (
      <VideoTile
        video={video}
        history={history}
        shape={shape}
        subtitle={shape === 'poster' ? undefined : clipLine(video)}
        inside={shape !== 'poster'}
        current={current}
        quick={picking ? false : onPage ? { onOpen: () => onPage(video) } : true}
        selected={selected}
        onClick={(e) => onPress(video, e.shiftKey)}
      />
    );
  },
  (a, b) =>
    a.video === b.video && a.shape === b.shape && a.current === b.current && a.picking === b.picking && a.selected === b.selected && a.onPress === b.onPress && a.onPage === b.onPage && sameWatch(watchPaths(b.video), a.history, b.history),
);

/** A grid's tile of a series, drawn again only for what it shows (see `GridVideo`): what was watched of any of its episodes. */
const GridSeries = memo(
  function GridSeries({ series, history, picking, selected, onPress }: {
    series: LibSeries;
    history: History;
    picking: boolean;
    selected: boolean | undefined;
    onPress: (series: LibSeries, range: boolean) => void;
  }) {
    return <SeriesTile series={series} history={history} quick={!picking} selected={selected} onClick={(e) => onPress(series, e.shiftKey)} />;
  },
  (a, b) =>
    a.series === b.series && a.picking === b.picking && a.selected === b.selected && a.onPress === b.onPress && (a.history === b.history || b.series.episodes.every((e) => sameWatch(watchPaths(e), a.history, b.history))),
);

/**
 * Films or clips as a grid of posters; one opens on its title page. While several are being chosen (`selecting`), a
 * click ticks a tile instead, with Shift for a range, and the tiles have no actions of their own.
 */
export function VideoGrid({ videos, history, label, onOpen, onPage, selecting, shape = 'poster' }: {
  videos: LibVideo[];
  history: History;
  label: string;
  onOpen: (video: LibVideo) => void;
  /** Where a click does not open the video's page (the upright videos' feed): its menu's way to that page. */
  onPage?: (video: LibVideo) => void;
  selecting?: Selecting;
  /** `wide` for clips, `tall` for upright videos: their pictures are thumbnails and frames, not posters, and the tile is all picture (its name and facts inside it). */
  shape?: 'poster' | 'wide' | 'tall';
}) {
  const playing = usePlayback().video?.id;
  const picking = selecting?.on ? selecting : undefined;
  const press = useLatest((v: LibVideo, range: boolean) => (picking ? picking.toggle({ video: v }, range) : onOpen(v)));
  const page = useLatest((v: LibVideo) => onPage?.(v));
  return (
    <TitleGrid shape={shape} aria-label={label}>
      {videos.map((v) => (
        <GridVideo key={v.id} video={v} history={history} shape={shape} current={playing === v.id} picking={!!picking} selected={picking?.has({ video: v })} onPress={press} onPage={onPage ? page : undefined} />
      ))}
    </TitleGrid>
  );
}

/** Series as a grid of posters; one opens on its title page, or is ticked while several are being chosen. */
export function SeriesGrid({ series, history, label, onOpen, selecting }: { series: LibSeries[]; history: History; label: string; onOpen: (series: LibSeries) => void; selecting?: Selecting }) {
  const picking = selecting?.on ? selecting : undefined;
  const press = useLatest((s: LibSeries, range: boolean) => (picking ? picking.toggle({ series: s }, range) : onOpen(s)));
  return (
    <TitleGrid shape="poster" aria-label={label}>
      {series.map((s) => (
        <GridSeries key={s.id} series={s} history={history} picking={!!picking} selected={picking?.has({ series: s })} onPress={press} />
      ))}
    </TitleGrid>
  );
}

/** A place a title belongs to: a shelf of Streaming on one of its categories (or the whole of it), or its saga. */
type Place = { id: string; label: string; shelf?: { shelf: 'movies' | 'series' | 'clips' | 'verticals'; category: string }; saga?: number };

/** A film's places: Movies, its first category, its saga when that has a page (two of its films or more). A clip's: Clips (an upright one's: its own section), its kind. */
export function placesOfVideo(video: LibVideo, films: LibVideo[], sagas = true): Place[] {
  if (isClip(video)) {
    const kind = video.clipKind;
    const shelf: 'verticals' | 'clips' = isVertical(video) ? 'verticals' : 'clips';
    return [
      { id: 'shelf', label: strings.streaming.views[shelf].label, shelf: { shelf, category: 'all' } },
      ...(kind ? [{ id: 'category', label: strings.clips.kinds[kind], shelf: { shelf, category: kind } }] : []),
    ];
  }
  const [category] = categoriesIn([video]);
  const saga = sagas && video.saga && sagasOf(films).some((s) => s.id === video.saga?.id) ? video.saga : null;
  return [
    { id: 'shelf', label: strings.streaming.views.movies.label, shelf: { shelf: 'movies', category: 'all' } },
    ...(category ? [{ id: 'category', label: categoryName(category), shelf: { shelf: 'movies' as const, category } }] : []),
    ...(saga ? [{ id: 'saga', label: saga.name, saga: saga.id }] : []),
  ];
}

/** A series' places: Series, then its first category. */
export function placesOfSeries(series: LibSeries): Place[] {
  const [category] = categoriesIn([series]);
  return [
    { id: 'shelf', label: strings.streaming.views.series.label, shelf: { shelf: 'series', category: 'all' } },
    ...(category ? [{ id: 'category', label: categoryName(category), shelf: { shelf: 'series' as const, category } }] : []),
  ];
}

/**
 * Where a title belongs, as links under its name (ux.md §6, 2026-12-10): "Movies › Horror › Alien". Only the places
 * that can be opened from here: a title opened from the Library has no shelves to go to, so it shows its saga alone.
 */
function Belongs({ places, onShelf, onSaga }: { places: Place[]; onShelf?: ShelfLink; onSaga?: (id: number) => void }) {
  const open = places.filter((p) => (p.shelf ? !!onShelf : !!onSaga));
  if (open.length === 0) return null;
  return (
    <Breadcrumb
      label={strings.nav.belongs}
      items={open}
      onNavigate={(id) => {
        const place = open.find((p) => p.id === id);
        if (place?.shelf) onShelf?.(place.shelf.shelf, place.shelf.category);
        else if (place?.saga != null) onSaga?.(place.saga);
      }}
    />
  );
}

/**
 * A film's or a clip's title page. Left part-way, its Play picks up there, with Start over beside it. A film with
 * several files is one title: which of them plays is chosen beside Play.
 */
export function VideoTitle({ video: title, films = [], onOpen, onPerson, onSaga, onShelf, onLabel, onCollection, backLabel, onBack, onMarked }: {
  video: LibVideo;
  /** The library's films, for what else belongs with this one. */
  films?: LibVideo[];
  onOpen?: (video: LibVideo) => void;
  onPerson?: (person: Credit) => void;
  /** Opens the page of the saga the film is of. */
  onSaga?: (id: number) => void;
  /** Shows a shelf of Streaming on a category: where the links under its name lead. */
  onShelf?: ShelfLink;
  /** Opens the page of one of its labels, and of one of its collections. */
  onLabel?: (name: string) => void;
  onCollection?: (id: number) => void;
  backLabel: string;
  onBack: () => void;
  /** The file was marked as something: the key of the series it is in now, if any. */
  onMarked?: (seriesKey: string | null) => void;
}) {
  const playback = usePlayback();
  const history = useHistory();
  const missing = useMissing();
  // The browser would open under Big Picture's window: "Open its page" is not shown there.
  const bigPicture = useBigPicture();
  const [asked, setAsked] = useState<string | null>(null);
  const [editing, setEditing] = useState<EditTarget | null>(null);
  const [picturing, setPicturing] = useState<EditTarget | null>(null);
  const [removing, setRemoving] = useState(false);
  const saved = useSaved();
  const trying = useTrying();
  const notify = useNotify();
  const versions = title.versions ?? [];
  const version = versions.find((v) => v.path === asked);
  const video = version ? asVersion(title, version) : title;
  /** Edit details: Type says what the file shown is and where it belongs, Files lists all the title's files. */
  const edit = (tab?: EditTab) => setEditing({ kind: 'movie', key: title.path, name: videoName(title), file: { video, title }, tab });
  const seen = playFor(video, history);
  const left = resumePoint(seen);
  const watched = seen?.finished ?? false;
  const info = useTitleInfo('movie', title.path, title);
  const among = (ids: string[]) => films.filter((f) => f.id !== title.id && filesOf(f).some((x) => ids.includes(x.id)));
  const all = filesOf(title).map((f) => f.path);
  // What a match is for: not the files that are with the film in doubt, which may be something else.
  const unsure = new Set(versions.filter((v) => v.doubt).flatMap((v) => partsOf(v)?.map((p) => p.path) ?? [v.path]));
  const sure = all.filter((p) => !unsure.has(p));
  // The file to look for, of a film in parts: the one that isn't there.
  const lost = (partsOf(video)?.find((p) => p.missing) ?? video).path;
  // A disk that sleeps is woken while the page is read, not after Play (Round P).
  useWake(video.missing ? null : video.path);
  // No backdrop yet: one is made from the video, ahead of the rest of the library's.
  const { path, backdrop, missing: gone } = video;
  useEffect(() => {
    if (!backdrop && !gone) wantFrames([path]);
  }, [path, backdrop, gone]);
  return (
    <TitlePage
      kind={kindName(video)}
      title={videoName(video)}
      path={<Belongs places={placesOfVideo(title, films, !!onSaga)} onShelf={onShelf} onSaga={onSaga} />}
      named={!!title.said && title.said.title !== title.title}
      facts={movieFacts(video)}
      badges={movieBadges(video)}
      languages={{ audio: languagesOf(video.audio), subtitles: languagesOf(video.subtitles) }}
      keep={{
        saved: filmSaved(saved, title),
        onSave: () => trying(saveFilm(saved, title)),
        item: itemOfFilm(title),
        watched,
        onWatched: () => trying(markPlays(copyPaths(video), !watched)),
      }}
      icon={<IconFileVideo size={48} />}
      poster={video.poster}
      backdrop={video.backdrop}
      overview={video.overview}
      rating={video.rating ? { value: video.rating, source: video.ratingSource } : null}
      // Looked for by what it was called before the person's own name for it (Edit details).
      match={video.missing ? undefined : { kind: 'movie', key: video.path, keys: sure.length > 1 ? sure : undefined, name: title.said?.title ?? videoName(video), year: (title.said ?? video).year, matched: !!video.matched }}
      play={
        video.missing
          ? { label: strings.missing.find, icon: <IconSearch />, onClick: () => missing.find({ path: lost, name: videoName(video) }) }
          : { label: left > 0 ? strings.videos.resume(formatTime(left)) : strings.videos.play, onClick: () => playback.playVideo(video) }
      }
      also={
        <>
          {!video.missing && left > 0 ? (
            <Button size="lg" onClick={() => playback.playVideo(video, { fromStart: true })}>
              {strings.videos.startOver}
            </Button>
          ) : undefined}
          {video.url && isDesktop() && !bigPicture ? (
            <Button size="lg" icon={<IconExternal />} onClick={() => void openClipPage(video.path).catch((e) => notify(strings.clips.pageFailed(String(e)), 'error'))}>
              {strings.clips.openPage}
            </Button>
          ) : undefined}
          {video.url ? (
            <Button size="lg" icon={<IconCopy />} onClick={() => void navigator.clipboard?.writeText(video.url ?? '').then(() => notify(strings.clips.linkCopied, 'info'), () => {})}>
              {strings.clips.copyLink}
            </Button>
          ) : undefined}
          {versions.length > 1 ? (
            <div className="mp-version-pick">
              <Select
                value={video.path}
                onChange={setAsked}
                options={versions.map(versionOption)}
                ariaLabel={strings.videos.versions(versions.length)}
              />
            </div>
          ) : undefined}
        </>
      }
      note={video.missing ? strings.missing.short : undefined}
      info={info}
      onPerson={onPerson}
      gear={[
        ...(isClip(video) ? [] : [{ key: 'files', label: strings.versions.menu, icon: <IconCopy size={16} />, onSelect: () => edit('files') }]),
        { key: 'info', label: strings.details.menu, icon: <IconInfo size={16} />, onSelect: () => edit('info') },
        { key: 'edit', label: strings.edit.details, icon: <IconEdit size={16} />, onSelect: () => edit() },
        { key: 'pictures', label: strings.pictures.menu, icon: <IconFileImage size={16} />, onSelect: () => setPicturing({ kind: 'movie', key: title.path, name: videoName(title) }) },
      ]}
      organised={{ video: title }}
      notice={isDesktop() ? <DoubtNote film={title} /> : undefined}
      onRemove={() => setRemoving(true)}
      onLabel={onLabel}
      onCollection={onCollection}
      onBack={onBack}
      backLabel={backLabel}
    >
      <EditDialog target={editing} onClose={() => setEditing(null)} onMarked={onMarked} />
      <PicturesDialog target={picturing} onClose={() => setPicturing(null)} />
      <RemoveTitle title={removing ? { name: videoName(title), paths: all } : null} onClose={() => setRemoving(false)} />
      {title.extras?.length ? (
        <MediaRow title={strings.clips.extras} headingLevel={3}>
          {title.extras.map((extra) => (
            <ExtraTile key={extra.id} extra={extra} history={history} />
          ))}
        </MediaRow>
      ) : undefined}
      {info && onOpen ? (
        <>
          <Cast info={info} onOpen={onPerson} />
          <MoreRow
            title={info.saga ?? ''}
            films={among(info.inSaga)}
            history={history}
            onOpen={onOpen}
            onSeeAll={onSaga && title.saga ? () => onSaga(title.saga!.id) : undefined}
          />
          <MoreRow title={strings.videos.similar} films={among(info.similar)} history={history} onOpen={onOpen} />
        </>
      ) : undefined}
    </TitlePage>
  );
}

/**
 * One episode as a card of the row: its picture (a frame of the video), number, name, length and how far it was
 * watched. Away from its series (what a search found), `of` says which series it is of, before its number.
 */
export function EpisodeTile({ episode, history, current, onOpen, of, ...rest }: TileRest & { episode: LibVideo; history: History; current: boolean; onOpen: () => void; of?: string }) {
  const image = usePoster(episode.still ?? episode.backdrop);
  const play = playFor(episode, history);
  const number = strings.videos.episodeNumber(episode.episode, episode.lastEpisode);
  return (
    <EpisodeCard
      title={episode.episodeTitle || number}
      overline={of ? [of, strings.videos.episodeShort(episode.season, episode.episode)].filter(Boolean).join(' · ') : episode.episodeTitle ? number : undefined}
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
export const NO_SEASON = -1;
export const seasonOf = (e: LibVideo) => e.season ?? NO_SEASON;
export const seasonName = (s: number) => strings.videos.season(s === NO_SEASON ? null : s);

/** A series' seasons in order. */
export function seasonsOf(series: LibSeries): number[] {
  return [...new Set(series.episodes.map(seasonOf))].sort((a, b) => a - b);
}

/**
 * A series' title page: its seasons and episodes, each with what was watched of it. Once the series was started,
 * Play goes on with it (the episode left part-way, or the next one) and the page opens on that episode's season.
 */
export function SeriesTitle({ series, season: asked, backLabel, onBack, onPerson, onEpisode, onShelf, onLabel, onCollection, onMarked }: {
  series: LibSeries;
  /** The season it opens on, when it is come back to from one of its episodes. */
  season?: number;
  backLabel: string;
  onBack: () => void;
  onPerson?: (person: Credit) => void;
  /** Opens an episode's own page (ux.md §6); without it, an episode plays. */
  onEpisode?: (episode: LibVideo) => void;
  /** Shows a shelf of Streaming on a category: where the links under its name lead. */
  onShelf?: ShelfLink;
  /** Opens the page of one of its labels, and of one of its collections. */
  onLabel?: (name: string) => void;
  onCollection?: (id: number) => void;
  /** All its episodes were said to be something else, in Edit details' Type (the series they joined, if they did). */
  onMarked?: (seriesKey: string | null) => void;
}) {
  const playback = usePlayback();
  const history = useHistory();
  const missing = useMissing();
  const [editing, setEditing] = useState<EditTarget | null>(null);
  const [picturing, setPicturing] = useState<EditTarget | null>(null);
  const [removing, setRemoving] = useState(false);
  /** An episode's Edit details: its name and description, its type, its files. */
  const editEpisode = (e: LibVideo, tab?: EditTab) =>
    setEditing({ kind: 'episode', key: e.path, name: strings.videos.episodeRow(e.episode, e.episodeTitle, e.lastEpisode), file: { video: e, series }, tab });
  /** An episode whose file's details are shown, that is being marked as something else, or whose files are listed. */
  const nsfw = useNsfwItem();
  const info = useTitleInfo('show', series.key, series);
  const saved = useSaved();
  const trying = useTrying();
  const seen = seriesState(series, history) === 'watched';
  const seasons = useMemo(() => seasonsOf(series), [series]);
  const started = seriesState(series, history) !== 'unwatched';
  const next = started ? nextEpisode(series, history) : null;
  // Specials (season 0) are listed but a series opens on its first real season, or on the one it goes on with.
  const [pickedSeason, setSeason] = useState(() => asked ?? (next ? seasonOf(next) : (seasons.find((s) => s > 0) ?? seasons[0] ?? NO_SEASON)));
  // An episode that was the only one of its season may be marked as something else: the season is gone then.
  const season = seasons.includes(pickedSeason) ? pickedSeason : (seasons.find((s) => s > 0) ?? seasons[0] ?? NO_SEASON);
  const episodes = series.episodes.filter((e) => seasonOf(e) === season);
  const first: LibVideo | undefined = next ?? episodes.find((e) => !e.missing);
  const resumes = !!first && resumePoint(playFor(first, history)) > 0;
  // The episode Play starts: its disk is woken while the page is read (Round P).
  useWake(first?.path);
  const realSeasons = seasons.filter((s) => s > 0).length;
  const [view, setView] = useRemembered<EpisodeView>('pastelmedia_episode_view', 'list', (v) => v === 'list' || v === 'row');
  // In the row, the episode the series goes on with is brought into view.
  const goesOn = next?.id;
  useEffect(() => {
    if (view !== 'row' || !goesOn) return;
    const card = document.querySelector<HTMLElement>(`[data-episode-id="${CSS.escape(goesOn)}"]`);
    card?.scrollIntoView?.({ inline: 'start', block: 'nearest' });
  }, [view, goesOn, season]);
  const open = (e: LibVideo) => (onEpisode ? onEpisode(e) : e.missing ? missing.find({ path: e.path, name: e.fileName }) : playback.playVideo(e, { source: { series } }));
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
      path={<Belongs places={placesOfSeries(series)} onShelf={onShelf} />}
      named={!!series.said && series.said.title !== series.title}
      facts={[
        series.year ? String(series.year) : '',
        realSeasons > 1 ? strings.videos.seasons(realSeasons) : '',
        strings.videos.episodes(series.episodes.length),
        genresOf(series).join(', '),
      ].filter(Boolean)}
      languages={{ audio: languagesOf(...series.episodes.map((e) => e.audio)), subtitles: languagesOf(...series.episodes.map((e) => e.subtitles)) }}
      keep={{
        saved: isSaved(saved, 'series', seriesKey(series)),
        onSave: () => trying(setSaved('series', seriesKey(series), !isSaved(saved, 'series', seriesKey(series)))),
        item: itemOfSeries(series),
        watched: seen,
        onWatched: () => trying(markPlays(series.episodes.flatMap(copyPaths), !seen)),
      }}
      icon={<IconMonitor size={48} />}
      poster={series.poster}
      backdrop={series.backdrop}
      overview={series.overview}
      rating={series.rating ? { value: series.rating, source: series.ratingSource } : null}
      match={series.key ? { kind: 'show', key: series.key, name: series.said?.title ?? series.title, year: (series.said ?? series).year, matched: !!series.matched } : undefined}
      play={
        first
          ? { label: (resumes ? strings.videos.resumeFrom : strings.videos.playFrom)(first.season, first.episode), onClick: () => playback.playVideo(first, { source: { series } }) }
          : null
      }
      info={info}
      onPerson={onPerson}
      gear={
        series.key
          ? [
              // Its second tab, Type, says what all its episodes are.
              { key: 'edit', label: strings.edit.details, icon: <IconEdit size={16} />, onSelect: () => setEditing({ kind: 'show', key: series.key ?? '', name: series.title, series }) },
              { key: 'pictures', label: strings.pictures.menu, icon: <IconFileImage size={16} />, onSelect: () => setPicturing({ kind: 'show', key: series.key ?? '', name: series.title }) },
            ]
          : undefined
      }
      organised={{ series }}
      onRemove={() => setRemoving(true)}
      onLabel={onLabel}
      onCollection={onCollection}
      onBack={onBack}
      backLabel={backLabel}
    >
      <RemoveTitle title={removing ? { name: series.title || strings.videos.unknownSeries, paths: series.episodes.flatMap((e) => filesOf(e).map((f) => f.path)) } : null} onClose={() => setRemoving(false)} />
      {/* The row names its own region; the list is named here. */}
      <section className="mp-section" aria-label={view === 'list' ? seasonName(season) : undefined}>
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
          // With several seasons the menu above names the one that shows; a single season has only this title.
          <MediaRow title={seasons.length > 1 ? strings.watch.episodes : seasonName(season)} headingLevel={3}>
            {episodes.map((e) => (
              <EpisodeTile key={e.id} episode={e} history={history} current={playback.video?.id === e.id} onOpen={() => open(e)} />
            ))}
          </MediaRow>
        ) : (
        <div role="list" className="mp-episodes">
          {episodes.map((e) => {
            const watched = videoState(e, history) === 'watched';
            return (
              <div role="listitem" key={e.id}>
                <ListRow
                  className={e.missing ? 'is-missing' : undefined}
                  // A click opens the episode's page: the mark says how it stands, not what a click does.
                  icon={e.missing ? <IconWarning size={18} /> : watched ? <IconCheck size={18} /> : onEpisode ? <IconFileVideo size={18} /> : <IconPlay size={18} />}
                  title={strings.videos.episodeRow(e.episode, e.episodeTitle, e.lastEpisode)}
                  description={[
                    lengthOf(e),
                    e.missing ? strings.missing.short : watched ? strings.videos.watched : leftLabel(e, history),
                    (e.versions?.length ?? 0) > 1 ? strings.versions.copies(e.versions?.length ?? 0) : '',
                    e.episode == null ? e.fileName : '',
                  ]
                    .filter(Boolean)
                    .join(' · ')}
                  aria-current={playback.video?.id === e.id ? 'true' : undefined}
                  onClick={() => open(e)}
                  actions={
                    isDesktop() ? (
                      <Menu
                        align="end"
                        ariaLabel={strings.videos.episodeMenu(strings.videos.episodeRow(e.episode, e.episodeTitle))}
                        items={[
                          { key: 'watched', label: watched ? strings.mine.markUnwatched : strings.mine.markWatched, icon: <IconCheck size={16} />, onSelect: () => trying(markPlays(copyPaths(e), !watched)) },
                          { key: 'files', label: strings.versions.menu, icon: <IconCopy size={16} />, onSelect: () => editEpisode(e, 'files') },
                          { key: 'info', label: strings.details.menu, icon: <IconInfo size={16} />, onSelect: () => editEpisode(e, 'info') },
                          { key: 'edit', label: strings.edit.details, icon: <IconEdit size={16} />, onSelect: () => editEpisode(e) },
                          { key: 'pictures', label: strings.pictures.menuOne, icon: <IconFileImage size={16} />, onSelect: () => setPicturing({ kind: 'episode', key: e.path, name: strings.videos.episodeRow(e.episode, e.episodeTitle, e.lastEpisode) }) },
                          ...[nsfw({ episode: e }, strings.videos.episodeRow(e.episode, e.episodeTitle, e.lastEpisode))].filter((item): item is MenuItem => !!item),
                        ]}
                      />
                    ) : undefined
                  }
                />
              </div>
            );
          })}
        </div>
        )}
      </section>
      {series.extras?.length ? (
        <MediaRow title={strings.clips.extras} headingLevel={3}>
          {series.extras.map((extra) => (
            <ExtraTile key={extra.id} extra={extra} history={history} />
          ))}
        </MediaRow>
      ) : undefined}
      {info ? <Cast info={info} onOpen={onPerson} /> : undefined}
      {/* Only what is said of the whole series leads elsewhere: an episode said to be something else leaves this page as it is. */}
      <EditDialog target={editing} onClose={() => setEditing(null)} onMarked={editing?.series ? onMarked : undefined} />
      <PicturesDialog target={picturing} onClose={() => setPicturing(null)} />
    </TitlePage>
  );
}
