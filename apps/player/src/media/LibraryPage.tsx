import { useEffect, useMemo, useRef, useState, type ButtonHTMLAttributes, type ReactNode } from 'react';
import {
  IconTag, IconClock, IconBookmark, Button, ConfirmModal, FilterChips, IconFileVideo, IconHeart, IconMonitor, IconMusic, IconPlay, IconPlus, IconTrash,
  BrowseLayout, IconButton, IconCheck, ListRow, MediaRow, Menu, Modal, SegmentedControl, TextButton, TitleGrid, TitleTile, Toolbar, ToolbarSpacer,
} from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { clearHistory, forgetPlays, markPlays, useHistory, type Play } from './history';
import { usePoster, type LibSeries, type LibTrack, type LibVideo, type Library } from './library';
import { titlesWith, useOrganise } from './organise';
import { OrganisedTile } from './OrganisedPage';
import { useOrganiseDialogs } from './OrganiseDialogs';
import { albumStillOpen, buildMusic } from './music';
import { AlbumsGrid, AlbumTile, OpenAlbum, SongsList } from './MusicPage';
import { PlaylistsPage } from './PlaylistsPage';
import { usePlaylists } from './playlists';
import { usePlayback, usePlayVideo } from './playback';
import { useRemembered } from './remember';
import { Nothing } from './States';
import { albumKey, filmKeys, savedOf, seriesKey, setSaved, useSaved } from './saved';
import { asVersion, continueWatching, hiddenOf, hideKey, shelve, videoName, type HomePick } from './streaming';
import { usePlaces, useTitles } from './useTitles';
import { leftLabel, SeriesTile, VideoGrid, VideoTile } from './VideoPages';
import { savedTitles, type WatchTitle } from './watchlists';
import { copyPaths, partsOf, playFor } from './parts';

type History = ReadonlyMap<string, Play>;
type Section = 'overview' | 'labels' | 'playlists' | 'saved' | 'history';
const SECTIONS = (Object.keys(strings.mine.sections) as Section[]).map((value) => ({ value, label: strings.mine.sections[value] }));
type SavedView = keyof typeof strings.mine.saved;
const SAVED = (Object.keys(strings.mine.saved) as SavedView[]).map((value) => ({ value, label: strings.mine.saved[value] }));
type HistoryView = keyof typeof strings.mine.history;
const HISTORY = (Object.keys(strings.mine.history) as HistoryView[]).map((value) => ({ value, label: strings.mine.history[value] }));
/** How many rows of the history are drawn at first, and with each "Show more". */
const PAGE = 60;

const nameOf = (p: HomePick) => (p.series ? p.series.title || strings.videos.unknownSeries : videoName(p.video));

/**
 * A title that was started: a wide tile that plays where it was left, with Play and what else can be done about it
 * over its picture, as on Home (its page, watched, saved, a watchlist, off Continue watching).
 */
function ContinueTile({ pick, history, onOpen, ...rest }: { pick: HomePick; history: History; onOpen: (pick: HomePick) => void } & Pick<ButtonHTMLAttributes<HTMLButtonElement>, 'tabIndex'>) {
  const playback = usePlayback();
  const notify = useNotify();
  const hide = () => void setSaved('hide', hideKey(pick), true).then(() => notify(strings.mine.hidden(nameOf(pick)), 'info'), (e) => notify(strings.playlists.failed(String(e)), 'error'));
  return (
    <VideoTile
      shape="wide"
      video={{ ...pick.video, poster: pick.video.poster ?? pick.series?.poster }}
      history={history}
      id={`continue:${pick.id}`}
      title={nameOf(pick)}
      subtitle={[pick.series ? strings.videos.episodeShort(pick.video.season, pick.video.episode) : '', leftLabel(pick.video, history)].filter(Boolean).join(' · ') || undefined}
      quick={{ series: pick.series, onOpen: () => onOpen(pick), onHide: hide }}
      onClick={() => playback.playVideo(pick.video, { source: pick.series && { series: pick.series } })}
      {...rest}
    />
  );
}

/** Something that was played: a film, an episode with its series, or a song. */
type Played = { play: Play; video?: LibVideo; series?: LibSeries; song?: LibTrack };

function playedOf(library: Library, history: History, kind: 'videos' | 'songs'): Played[] {
  const videos = new Map<string, { video: LibVideo; series?: LibSeries }>();
  // Every file of a film, also each part of one that is in several: the film is what was played.
  for (const m of library.movies) {
    for (const path of copyPaths(m)) videos.set(path, { video: m });
    for (const v of m.versions ?? []) for (const path of copyPaths(asVersion(m, v))) videos.set(path, { video: asVersion(m, v) });
  }
  for (const series of library.series) {
    for (const e of series.episodes) {
      for (const path of copyPaths(e)) videos.set(path, { video: e, series });
      for (const v of e.versions ?? []) for (const path of copyPaths(asVersion(e, v))) videos.set(path, { video: asVersion(e, v), series });
    }
  }
  const songs = new Map(library.tracks.map((t) => [t.path, t]));
  // A film in parts is listed once, by its part played last, with what was watched of the whole film.
  const listed = new Set<string>();
  return [...history.values()]
    .filter((p) => p.lastPlayedAt > 0)
    .sort((a, b) => b.lastPlayedAt - a.lastPlayedAt)
    .flatMap((play): Played[] => {
      if (kind === 'songs') {
        const song = songs.get(play.path);
        return song ? [{ play, song }] : [];
      }
      const v = videos.get(play.path);
      if (!v) return [];
      if (!partsOf(v.video)) return [{ play, ...v }];
      if (listed.has(v.video.path)) return [];
      listed.add(v.video.path);
      return [{ play: playFor(v.video, history) ?? play, ...v }];
    });
}

/** "Today", "Yesterday", or the day. */
function dayOf(seconds: number): string {
  const d = new Date(seconds * 1000);
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(d).setHours(0, 0, 0, 0)) / 86_400_000);
  return days <= 0 ? strings.mine.today : days === 1 ? strings.mine.yesterday : d.toLocaleDateString(undefined, { dateStyle: 'full' });
}

function PlayedRow({ played, history, onOpen }: { played: Played; history: History; onOpen: (p: Played) => void }) {
  const playback = usePlayback();
  const notify = useNotify();
  const { play, video, series, song } = played;
  const poster = usePoster(video ? (series?.poster ?? video.poster ?? video.still ?? video.backdrop) : null, 'tile');
  const failed = (e: unknown) => notify(strings.playlists.failed(String(e)), 'error');
  const time = new Date(play.lastPlayedAt * 1000).toLocaleTimeString(undefined, { timeStyle: 'short' });
  const name = song ? song.title : series ? series.title || strings.videos.unknownSeries : video ? videoName(video) : '';
  const about = song
    ? [song.artist, song.album]
    : [series && video ? strings.videos.episodeShort(video.season, video.episode) : '', series ? (video?.episodeTitle ?? '') : video?.year ? String(video.year) : '', play.finished ? strings.videos.watched : video ? leftLabel(video, history) : ''];
  const start = () => {
    if (song) playback.playTracks([song], 0);
    else if (video) playback.playVideo(video, { source: series && { series } });
  };
  return (
    <div role="listitem">
      <ListRow
        icon={song ? <IconMusic size={18} /> : series ? <IconMonitor size={18} /> : <IconFileVideo size={18} />}
        {...(song ? {} : { picture: poster ?? null })}
        title={name}
        description={[...about, time].filter(Boolean).join(' · ')}
        onClick={() => (song ? start() : onOpen(played))}
        actions={
          <Menu
            align="end"
            ariaLabel={strings.videos.episodeMenu(name)}
            items={[
              { key: 'play', label: strings.videos.play, icon: <IconPlay size={16} />, onSelect: start },
              ...(video
                ? [{ key: 'watched', label: play.finished ? strings.mine.markUnwatched : strings.mine.markWatched, icon: <IconCheck size={16} />, onSelect: () => void markPlays(video ? copyPaths(video) : [play.path], !play.finished).catch(failed) }]
                : []),
              { key: 'forget', label: strings.mine.forget, icon: <IconTrash size={16} />, onSelect: () => void forgetPlays(video ? copyPaths(video) : [play.path]).catch(failed) },
            ]}
          />
        }
      />
    </div>
  );
}

/** What was played, by day, the latest first. */
function PlayedList({ list, history, onOpen }: { list: Played[]; history: History; onOpen: (p: Played) => void }) {
  const [most, setMost] = useState(PAGE);
  const days: { day: string; items: Played[] }[] = [];
  for (const p of list.slice(0, most)) {
    const day = dayOf(p.play.lastPlayedAt);
    const last = days[days.length - 1];
    if (last?.day === day) last.items.push(p);
    else days.push({ day, items: [p] });
  }
  return (
    <div className="mp-parts">
      {days.map((d) => (
        <section key={d.day} className="mp-section" aria-label={d.day}>
          <h3 className="mp-heading-sm">{d.day}</h3>
          <div role="list" className="mp-episodes">
            {d.items.map((p) => (
              <PlayedRow key={p.play.path} played={p} history={history} onOpen={onOpen} />
            ))}
          </div>
        </section>
      ))}
      {list.length > most ? (
        <div className="mp-more">
          <Button onClick={() => setMost(most + PAGE)}>{strings.mine.more}</Button>
        </div>
      ) : undefined}
    </div>
  );
}

/**
 * The Library: what a person made and kept. Watchlists of films and series, playlists of songs, what they saved, and
 * what they played, with Continue watching; the overview has the first of each. Titles and albums open here, so Back
 * returns here.
 */
export function LibraryPage({ library }: { library: Library }) {
  const [section, setSection] = useRemembered<Section>('pastelmedia_library_section', 'overview', (v) => SECTIONS.some((s) => s.value === v));
  // Playlists is another page's tree, so the sections are drawn anew there: a section chosen with the keyboard keeps
  // the focus on its button all the same.
  const keepInSections = useRef(false);
  useEffect(() => {
    if (!keepInSections.current) return;
    keepInSections.current = false;
    if (document.activeElement !== document.body) return;
    const chosen = Array.from(document.querySelectorAll<HTMLElement>('[data-mp-sections] [role="radio"][aria-checked="true"]'));
    chosen.find((radio) => !radio.closest('[data-mp-page="idle"], [hidden], [inert]'))?.focus();
  }, [section]);
  const [savedView, setSavedView] = useRemembered<SavedView>('pastelmedia_library_saved', 'titles', (v) => SAVED.some((s) => s.value === v));
  const [historyView, setHistoryView] = useRemembered<HistoryView>('pastelmedia_library_history', 'continuing', (v) => HISTORY.some((s) => s.value === v));
  const history = useHistory();
  const saved = useSaved();
  const playlists = usePlaylists();
  const org = useOrganise();
  const organise = useOrganiseDialogs();
  const notify = useNotify();
  const [album, setAlbum] = useState<{ id: string; song?: string } | null>(null);
  const leaving = usePlaces(album ? 1 : 0);
  const [playlist, setPlaylist] = useState<string | null>(null);
  const [clearing, setClearing] = useState(false);
  const shelves = useMemo(() => shelve(library, history), [library, history]);
  const music = useMemo(() => buildMusic({ tracks: library.tracks, albums: library.albums }), [library.tracks, library.albums]);
  const stack = useTitles({ library, shelves, history, backLabel: strings.pages.playlists.label });

  const continuing = useMemo(() => continueWatching(shelves, history, hiddenOf(saved)), [shelves, history, saved]);
  const titles = useMemo<WatchTitle[]>(() => savedTitles([...saved.values()], shelves.films, shelves.series), [saved, shelves]);
  const albums = useMemo(() => {
    const keys = savedOf(saved, 'album').map((s) => s.key);
    return music.albums.filter((a) => keys.includes(albumKey(a))).sort((a, b) => keys.indexOf(albumKey(a)) - keys.indexOf(albumKey(b)));
  }, [saved, music]);
  const songs = useMemo(() => {
    const byId = new Map(library.tracks.map((t) => [t.id, t]));
    return savedOf(saved, 'song').map((s) => byId.get(s.key)).filter((t): t is LibTrack => !!t);
  }, [saved, library]);
  const watched = useMemo(() => playedOf(library, history, 'videos'), [library, history]);
  const heard = useMemo(() => playedOf(library, history, 'songs'), [library, history]);

  // The tile that opened a title's page gets the focus back when the page closes.
  // The upright videos that were liked, the latest like first: by whichever of a video's files the like was given.
  const likedVideos = useMemo(() => {
    const byKey = new Map(shelves.verticals.flatMap((v) => filmKeys(v).map((k) => [k, v] as const)));
    return [...new Set(savedOf(saved, 'like').map((s) => byKey.get(s.key)).filter((v): v is LibVideo => !!v))];
  }, [saved, shelves]);
  // One opens in the feed, with the other liked ones around it.
  const playVideo = usePlayVideo();
  const playLiked = (v: LibVideo) => playVideo(v, { source: { list: likedVideos.filter((x) => !x.missing), feed: { name: strings.mine.saved.videos } }, fromStart: true });
  const openTitle = (t: WatchTitle) => (t.film ? stack.open({ kind: 'video', id: t.film.id }, `saved:${t.film.id}`) : stack.open({ kind: 'series', id: seriesKey(t.series) }, `saved:${t.series.id}`));
  const openPick = (p: HomePick) => stack.open(p.series ? { kind: 'series', id: seriesKey(p.series) } : { kind: 'video', id: p.video.id }, `continue:${p.id}`);
  const openPlayed = (p: Played) => {
    if (p.series) stack.open({ kind: 'series', id: seriesKey(p.series) });
    else if (p.video) stack.open({ kind: 'video', id: p.video.id });
  };

  if (stack.view) return <>{stack.view}</>;
  const showAlbum = (id: string) => {
    leaving();
    setAlbum({ id, song: music.albums.find((a) => a.id === id)?.tracks[0]?.id });
  };
  const openAlbum = album === null ? undefined : albumStillOpen(music, album);
  if (openAlbum) return <OpenAlbum key={openAlbum.id} album={openAlbum} backLabel={strings.pages.playlists.label} onBack={() => setAlbum(null)} />;

  const head = (
    <SegmentedControl
      options={SECTIONS}
      value={section}
      onChange={(to) => {
        keepInSections.current = !!document.activeElement?.closest('[data-mp-sections]');
        setSection(to);
      }}
      ariaLabel={strings.mine.sectionsLabel}
      data-mp-sections=""
    />
  );
  // Each section is a shelf (ux.md §6, the restyle): at the top the sections, with what acts on that section
  // at their end, and its chips under them; the tiles, the rows or the list below. No cards (2026-12-23).
  const page = (content: ReactNode, { end, chips }: { end?: ReactNode; chips?: ReactNode } = {}) => (
    <BrowseLayout
      bare
      label={strings.mine.sections[section]}
      toolbar={
        <div className="mp-toolbar-lines">
          <div className="mp-toolbar-line">
            {head}
            {end ? <div className="mp-toolbar-end">{end}</div> : undefined}
          </div>
          {chips ? (
            <Toolbar label={strings.mine.controls} className="mp-toolbar">
              {chips}
            </Toolbar>
          ) : undefined}
        </div>
      }
    >
      {content}
    </BrowseLayout>
  );
  const titleTile = (t: WatchTitle) =>
    t.film ? (
      <VideoTile key={`f${t.film.id}`} video={t.film} history={history} id={`saved:${t.film.id}`} quick onClick={() => openTitle(t)} />
    ) : (
      <SeriesTile key={`s${t.series.id}`} series={t.series} history={history} id={`saved:${t.series.id}`} quick onClick={() => openTitle(t)} />
    );
  // The person's own labels: each opens its page over this one. (Collections and watchlists are Streaming's since 2026-12-09.)
  const labelTile = (l: (typeof org.labels)[number]) => (
    <OrganisedTile key={l.name} icon="label" name={l.name} titles={titlesWith(org, shelves, { label: l.name })} id={`label:${l.name}`} onOpen={() => stack.openLabel(l.name)} />
  );
  const likedTile = (
    <TitleTile
      title={strings.mine.liked}
      subtitle={strings.playlists.songs(songs.length)}
      icon={<IconHeart size={28} filled />}
      onClick={() => {
        setSection('saved');
        setSavedView('songs');
      }}
    />
  );

  if (section === 'playlists') {
    return <PlaylistsPage library={library} head={head} first={songs.length > 0 ? likedTile : undefined} start={playlist} onStarted={() => setPlaylist(null)} />;
  }
  if (section === 'labels') {
    const count = org.labels.length;
    const make = organise.newLabel;
    const word = strings.organise.newLabel;
    return page(
      count > 0 ? (
        <TitleGrid shape="poster" aria-label={strings.mine.sections[section]}>{org.labels.map(labelTile)}</TitleGrid>
      ) : (
        <Nothing size="page"
          icon={<IconTag />}
          title={strings.empty.labels}
          action={
            <Button variant="primary" icon={<IconPlus />} onClick={make}>
              {word}
            </Button>
          }
        >
          {strings.organise.noLabels}
        </Nothing>
      ),
      {
        end:
          count > 0 ? (
            <>
              <span className="mp-note">{strings.organise.countLabels(count)}</span>
              <IconButton label={word} surface={0} onClick={make}>
                <IconPlus size={20} />
              </IconButton>
            </>
          ) : undefined,
      },
    );
  }
  if (section === 'saved') {
    return page(
      savedView === 'titles' ? (
        titles.length > 0 ? (
          <TitleGrid shape="poster" aria-label={strings.mine.saved.titles}>
            {titles.map(titleTile)}
          </TitleGrid>
        ) : (
          <Nothing size="page" icon={<IconBookmark />} title={strings.empty.savedTitles}>{strings.mine.noTitles}</Nothing>
        )
      ) : savedView === 'albums' ? (
        albums.length > 0 ? (
          <AlbumsGrid albums={albums} onOpen={showAlbum} />
        ) : (
          <Nothing size="page" icon={<IconHeart />} title={strings.empty.savedAlbums}>{strings.mine.noAlbums}</Nothing>
        )
      ) : savedView === 'videos' ? (
        likedVideos.length > 0 ? (
          <VideoGrid videos={likedVideos} history={history} label={strings.mine.saved.videos} onOpen={playLiked} onPage={(v) => stack.open({ kind: 'video', id: v.id }, v.id)} shape="tall" />
        ) : (
          <Nothing size="page" icon={<IconHeart />} title={strings.empty.likedVideos}>{strings.mine.noVideos}</Nothing>
        )
      ) : songs.length > 0 ? (
        <SongsList songs={songs} label={strings.mine.liked} bare />
      ) : (
        <Nothing size="page" icon={<IconHeart />} title={strings.empty.likedSongs}>{strings.mine.noSongs}</Nothing>
      ),
      { chips: <FilterChips options={SAVED} value={savedView} onChange={setSavedView} ariaLabel={strings.mine.sections.saved} /> },
    );
  }
  if (section === 'history') {
    const rows = historyView === 'songs' ? heard : watched;
    return page(
      historyView === 'continuing' ? (
        continuing.length > 0 ? (
          <TitleGrid shape="wide" aria-label={strings.mine.history.continuing}>
            {continuing.map((p) => (
              <ContinueTile key={p.id} pick={p} history={history} onOpen={openPick} />
            ))}
          </TitleGrid>
        ) : (
          <Nothing size="page" icon={<IconPlay />} title={strings.empty.continuing}>{strings.mine.noContinuing}</Nothing>
        )
      ) : rows.length > 0 ? (
        <PlayedList key={historyView} list={rows} history={history} onOpen={openPlayed} />
      ) : (
        <Nothing size="page" icon={<IconClock />} title={historyView === 'songs' ? strings.empty.heard : strings.empty.watched}>{historyView === 'songs' ? strings.mine.noHeard : strings.mine.noWatched}</Nothing>
      ),
      {
        chips: (
          <>
            <FilterChips options={HISTORY} value={historyView} onChange={setHistoryView} ariaLabel={strings.mine.sections.history} />
            <ToolbarSpacer />
            {historyView !== 'continuing' && (watched.length > 0 || heard.length > 0) ? <TextButton onClick={() => setClearing(true)}>{strings.mine.clear}</TextButton> : undefined}
            <Modal isOpen={clearing} title={strings.mine.clearTitle} onClose={() => setClearing(false)} dismissible>
              <ConfirmModal
                message={strings.mine.clearMessage}
                onConfirm={() => void clearHistory().catch((e) => notify(strings.playlists.failed(String(e)), 'error'))}
                onClose={() => setClearing(false)}
              />
            </Modal>
          </>
        ),
      },
    );
  }

  const nothing = continuing.length + org.labels.length + titles.length + playlists.length + albums.length + songs.length === 0;
  const see = (to: Section, then?: () => void) => () => {
    setSection(to);
    then?.();
  };
  return page(
    nothing ? (
      <Nothing size="page" icon={<IconBookmark />} title={strings.empty.library}>{strings.pages.playlists.empty}</Nothing>
    ) : (
      <div className="mp-home">
        {continuing.length > 0 ? (
          <MediaRow title={strings.mine.history.continuing} onSeeAll={see('history', () => setHistoryView('continuing'))}>
            {continuing.slice(0, 12).map((p) => (
              <ContinueTile key={p.id} pick={p} history={history} onOpen={openPick} />
            ))}
          </MediaRow>
        ) : undefined}
        {org.labels.length > 0 ? (
          <MediaRow title={strings.mine.sections.labels} onSeeAll={see('labels')}>
            {org.labels.slice(0, 12).map(labelTile)}
          </MediaRow>
        ) : undefined}
        {titles.length > 0 ? (
          <MediaRow title={strings.mine.savedTitles} onSeeAll={see('saved', () => setSavedView('titles'))}>
            {titles.slice(0, 20).map(titleTile)}
          </MediaRow>
        ) : undefined}
        {playlists.length > 0 || songs.length > 0 ? (
          <MediaRow title={strings.mine.sections.playlists} onSeeAll={see('playlists')}>
            {[
              ...(songs.length > 0 ? [<TitleTile key="liked" title={strings.mine.liked} subtitle={strings.playlists.songs(songs.length)} icon={<IconHeart size={28} filled />} onClick={see('saved', () => setSavedView('songs'))} />] : []),
              ...playlists.slice(0, 12).map((p) => (
                <TitleTile key={p.id} title={p.name} subtitle={strings.playlists.songs(p.paths.length)} icon={<IconMusic size={28} />} onClick={see('playlists', () => setPlaylist(String(p.id)))} />
              )),
            ]}
          </MediaRow>
        ) : undefined}
        {albums.length > 0 ? (
          <MediaRow title={strings.mine.savedAlbums} onSeeAll={see('saved', () => setSavedView('albums'))}>
            {albums.slice(0, 20).map((a) => (
              <AlbumTile key={a.id} album={a} current={false} onOpen={() => showAlbum(a.id)} />
            ))}
          </MediaRow>
        ) : undefined}
      </div>
    ),
  );
}
