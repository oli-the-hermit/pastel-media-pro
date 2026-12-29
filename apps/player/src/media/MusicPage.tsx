import { memo, useEffect, useMemo, useRef, useState, type ButtonHTMLAttributes } from 'react';
import {
  AlbumPage, BrowseLayout, Button, Card, Combobox, FilterChips, IconButton, IconEdit, IconExternal, IconFile, IconFileImage, IconInfo, IconLayers, IconMusic, IconPlay, IconSearch, IconSettings, IconShuffle, IconUser, LabelsProvider, Menu, Notice,
  TitleGrid, TitleHeader, TitleTile, Toolbar, ToolbarSpacer, TrackList, iconButtonClass,
  type ComboboxOption, type MenuItem,
} from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { useSettings } from '../settings';
import { blockedInBigPicture, useBigPicture } from '../shell/bigPicture';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { PageNav } from './PageNav';
import { Nothing } from './States';
import { ArtistMatchDialog } from './ArtistDialogs';
import { albumGroups, artistDetails, artistLookOk, artistReasons, openArtistPage, personLine, useArtistInfo, useArtistNames } from './artistLookup';
import { AlbumMatchDialog, CreditsDialog, EditionDialog, SongFilesDialog, type AlbumTarget, type CreditsTarget, type EditionTarget, type SongFilesTarget } from './AlbumDialogs';
import { CompareDialog, type CompareTarget } from './AlbumCompare';
import { CoverDialog, type CoverTarget } from './CoverDialog';
import { useHistory } from './history';
import { AddButtons } from './LibraryFolders';
import { useMissing } from './missing';
import { shuffled } from './listing';
import { toAlbum, toTrack, useCover, useLibraryChanges, useLibraryReads, type LibTrack, type Library } from './library';
import {
  MUSIC_SORTS, MUSIC_VIEWS, albumStillOpen, artistId, asLibAlbum, buildMusic, searchMusic, sortAlbums, sortArtists, sortSongs, suggestMusic, withOtherNames,
  type AlbumEntry, type ArtistEntry, type MusicSort, type MusicView,
} from './music';
import { albumLookOk, creditLines, firstOf, kindOf, lookupFailure, reasonsOf, searchOf, useAlbumInfo, type AlbumInfo } from './musicLookup';
import { MusicEditDialog, type MusicEditTarget } from './MusicEditDialog';
import { usePlayback } from './playback';
import { useAddToPlaylist } from './PlaylistActions';
import { useQueueActions } from './QueueActions';
import { useRemembered } from './remember';
import { sameItems, useLatest } from './steady';
import { albumKey, isSaved, savedOf, setSaved, useSaved } from './saved';
import { SortMenu } from './SortMenu';
import { TileSizeSlider } from './TileSizeSlider';
import { usePlaces } from './useTitles';

const VIEW_OPTIONS = MUSIC_VIEWS.map((value) => ({ value, label: strings.music.views[value] }));
const DEFAULT_SORTS: Record<MusicView, MusicSort> = { songs: 'az', albums: 'az', artists: 'az' };

/** What is open over the lists: an album, or an artist (and maybe one of their albums over them). */
type Opened = {
  kind: 'album' | 'artist';
  id: string;
  /** An album's first song, to find the album by when it was made one with another. */
  song?: string;
  /** The artist's id before they were renamed: shown until the library was read again. */
  was?: string;
};

const albumName = (a: AlbumEntry) => a.title || strings.music.noAlbum;
const artistName = (name: string) => name || strings.music.unknownArtist;

export function AlbumTile({ album, current, onOpen, ...rest }: { album: AlbumEntry; current: boolean; onOpen: () => void } & Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'title'>) {
  const cover = useCover(album.coverId);
  const year = album.year ? String(album.year) : undefined;
  return (
    <TitleTile
      title={albumName(album)}
      // Two albums of one name are told apart by their years, which the pill says already
      subtitle={strings.music.albumSubtitle(album.various ? strings.music.variousArtists : artistName(album.artist), album.apart === year ? undefined : album.apart)}
      tag={year}
      image={cover}
      icon={<IconMusic size={28} />}
      current={current}
      unavailable={album.tracks.every((t) => t.missing) ? strings.missing.short : undefined}
      data-tile-id={album.id}
      onClick={onOpen}
      {...rest}
    />
  );
}

/** "Edit details…" of a song, for its row's menu. Only the desktop app keeps edits. */
const editSong = (song: LibTrack, open: (target: MusicEditTarget) => void): MenuItem[] =>
  isDesktop() ? [{ key: 'edit', label: strings.edit.details, icon: <IconEdit size={16} />, onSelect: () => open({ kind: 'song', key: song.id, name: song.title }) }] : [];

/** The songs a person likes, by id, and the heart that changes it. */
export function useLikes(): { liked: ReadonlySet<string>; like: (id: string, on: boolean) => void } {
  const saved = useSaved();
  const notify = useNotify();
  const liked = useMemo(() => new Set(savedOf(saved, 'song').map((s) => s.key)), [saved]);
  return { liked, like: (id, on) => void setSaved('song', id, on).catch((e) => notify(strings.playlists.failed(String(e)), 'error')) };
}

/** The same album to look at: its name, who it is by, its cover and its songs. */
const sameAlbum = (a: AlbumEntry, b: AlbumEntry) =>
  a === b || (a.id === b.id && a.title === b.title && a.artist === b.artist && a.various === b.various && a.year === b.year && a.coverId === b.coverId && a.apart === b.apart && sameItems(a.tracks, b.tracks));

/** A grid's album, drawn again only when the album itself changes, or whether it is the one that plays. */
const GridAlbum = memo(
  function GridAlbum({ album, current, onPress }: { album: AlbumEntry; current: boolean; /** Never changes (`useLatest`). */ onPress: (id: string) => void }) {
    return <AlbumTile album={album} current={current} onOpen={() => onPress(album.id)} />;
  },
  (a, b) => a.current === b.current && a.onPress === b.onPress && sameAlbum(a.album, b.album),
);

export function AlbumsGrid({ albums, label = strings.music.albums, onOpen }: { albums: AlbumEntry[]; label?: string; onOpen: (id: string) => void }) {
  const playing = usePlayback().current?.id;
  const press = useLatest(onOpen);
  return (
    <TitleGrid aria-label={label}>
      {albums.map((a) => (
        <GridAlbum key={a.id} album={a} current={!!playing && a.tracks.some((t) => t.id === playing)} onPress={press} />
      ))}
    </TitleGrid>
  );
}

/**
 * Songs as a list: their number in it, title and artist, album, when they were added, length. The whole list is
 * handed over: the design system's TrackList draws only the rows near the screen once there are many. `bare` inside a
 * shelf (which has no cards, 2026-12-23), else on a card of its own.
 */
export function SongsList({ songs, label, bare = false }: { songs: LibTrack[]; label: string; bare?: boolean }) {
  const playback = usePlayback();
  const addTo = useAddToPlaylist();
  const queueThem = useQueueActions();
  const missing = useMissing();
  const { liked, like } = useLikes();
  const [detailing, setDetailing] = useState<MusicEditTarget | null>(null);
  const byId = useMemo(() => new Map(songs.map((t) => [t.id, t])), [songs]);
  const tracks = useMemo(
    () =>
      songs.map((t, i) => ({
        ...toTrack(t),
        number: i + 1,
        addedAt: t.addedAt ? new Date(t.addedAt * 1000).toISOString() : undefined,
      })),
    [songs],
  );
  const list = (
    <TrackList
      tracks={tracks}
      ariaLabel={label}
      columns={{ album: true, added: songs.some((t) => t.addedAt) }}
      likedIds={liked}
      onLikedChange={(t, on) => like(t.id, on)}
      currentId={playback.current?.id}
      playing={playback.engine.playing}
      onPlay={(t) => {
        if (playback.current?.id === t.id) playback.engine.toggle();
        else playback.playTracks(songs, songs.findIndex((x) => x.id === t.id));
      }}
      onPause={playback.engine.pause}
      onUnavailable={(t) => {
        const song = byId.get(t.id);
        if (song) missing.find({ path: song.path, name: song.title });
      }}
      rowActions={(t) => {
        const song = byId.get(t.id);
        if (song?.missing) return missing.menu({ path: song.path, name: song.title });
        return song ? [...queueThem([song]), ...addTo([song.path]), ...editSong(song, setDetailing)] : [];
      }}
    />
  );
  return (
    <>
      {bare ? list : <Card padding="sm">{list}</Card>}
      <MusicEditDialog target={detailing} onClose={() => setDetailing(null)} />
    </>
  );
}

/** "Released" is the day an album first came out, whichever edition the files are. */
const ALBUM_WORDS = { released: strings.album.firstReleased };

/**
 * What is known of an album beyond its songs and has no place on its card: when it first came out (when only the
 * month or the year is known, or it is another year than the files say), its genres, and "9 of 12 songs" when the
 * album has more songs than are here. Nothing while nothing of it is known.
 */
function AlbumMore({ info, year }: { info: AlbumInfo | null; year: number | null }) {
  if (!info) return null;
  const first = firstOf(info.first);
  const parts = [
    first?.words && (first.words !== String(first.year) || first.year !== year) ? strings.album.firstReleasedIn(first.words) : '',
    info.genres.join(', '),
    // Said by the header itself when the songs that are not here are listed
    info.editionSongs && info.songs < info.editionSongs && !info.absent?.length ? strings.album.part(info.songs, info.editionSongs) : '',
  ].filter(Boolean);
  if (parts.length === 0) return null;
  return (
    <p className="mp-title-facts mp-album-more">
      {parts.map((p) => (
        <span key={p}>{p}</span>
      ))}
    </p>
  );
}

/** The other copies the library holds of each song, by the id of the copy that shows (`MusicIndex.copiesOf`). */
type Copies = ReadonlyMap<string, LibTrack[]>;
const NO_COPIES: Copies = new Map();

export function OpenAlbum({ album, backLabel, onBack, copiesOf = NO_COPIES }: { album: AlbumEntry; backLabel: string; onBack: () => void; copiesOf?: Copies }) {
  // A cover found online while the page is open is shown once the library was read again (the app knows it by then).
  const cover = useCover(album.coverId, useLibraryReads());
  // What was found of it online, once "Look up my music" is on (Settings → Online); its own tags come first.
  // Read again whenever the library says it changed: a lookup that ended, a pick, another edition.
  const info = useAlbumInfo(album.lookup, useLibraryChanges());
  const [finding, setFinding] = useState<AlbumTarget | null>(null);
  const [editing, setEditing] = useState<EditionTarget | null>(null);
  const [crediting, setCrediting] = useState<CreditsTarget | null>(null);
  const [filing, setFiling] = useState<SongFilesTarget | null>(null);
  const [detailing, setDetailing] = useState<MusicEditTarget | null>(null);
  const [covering, setCovering] = useState<CoverTarget | null>(null);
  const [comparing, setComparing] = useState<CompareTarget | null>(null);
  const [seen, setSeen] = useState(false);
  const playback = usePlayback();
  const addTo = useAddToPlaylist();
  const queueThem = useQueueActions();
  const missing = useMissing();
  const tracks = album.tracks;
  const { liked, like } = useLikes();
  const saved = useSaved();
  const notify = useNotify();
  const key = albumKey(album);
  const kind = useMemo(() => kindOf(info), [info]);
  const view = useMemo(() => {
    const whole = toAlbum({ ...asLibAlbum(album), artist: album.various ? strings.music.variousArtists : album.artist }, tracks, cover, {
      ...(kind ? { kind: kind.kind } : {}),
      label: info?.label ? [info.label, info.catalog].filter(Boolean).join(' · ') : undefined,
      releaseDate: firstOf(info?.first ?? null)?.date,
    });
    // The whole track list (ux.md §6): the songs of the edition that are not here stand in their places, greyed
    // out, and do not play. A song here with no number stays after the others.
    const absent = (info?.absent ?? []).map((a) => ({
      id: `absent:${a.disc}:${a.number}`,
      title: a.title,
      artist: a.artist || whole.artist,
      album: whole.title,
      duration: a.secs ?? 0,
      number: a.number,
      disc: a.disc,
      cover,
      unavailable: strings.album.notHere,
    }));
    if (absent.length === 0) return whole;
    const at = (t: { disc?: number; number?: number }) => (t.disc ?? 1) * 10_000 + (t.number ?? 9_999);
    return { ...whole, tracks: [...whole.tracks, ...absent].sort((a, b) => at(a) - at(b)) };
  }, [album, tracks, cover, info, kind]);
  // The design system names four kinds: the word for this one ("Live album", "Soundtrack") is said in its place.
  // The header's words: the album's kind as MusicBrainz names it, and "3 of 12 songs" when the songs that are not
  // here are listed with the others.
  const kindWords = useMemo(() => {
    const part = view.tracks.length > tracks.length ? strings.album.part(tracks.length, view.tracks.length) : '';
    if (!kind && !part) return undefined;
    return { ...(kind ? { album: kind.word, ep: kind.word, single: kind.word, compilation: kind.word } : {}), ...(part ? { songOne: part, songOther: part } : {}) };
  }, [kind, view, tracks]);
  const playingHere = playback.current != null && tracks.some((t) => t.id === playback.current?.id);
  const lookup = album.lookup;
  const target: AlbumTarget | null = lookup ? { key: lookup, ...(album.various ? { title: album.title, artist: '' } : searchOf(album.title, album.artist)) } : null;
  const matched = info?.state === 'matched' || info?.state === 'chosen';
  // What can be done about the album itself, in its header's corner, as on a title's page (ux.md §6): which album it
  // is, then the gear with its details and its edition. The songs' own menus and the ⋮ act on the songs.
  const gear: MenuItem[] = [
    { key: 'edit', label: strings.edit.details, icon: <IconEdit size={16} />, onSelect: () => setDetailing({ kind: 'album', key: album.coverId, name: album.title, various: album.various }) },
    { key: 'cover', label: strings.album.cover.menu, icon: <IconFileImage size={16} />, onSelect: () => setCovering({ id: album.coverId, name: album.title }) },
    ...(info?.on && matched && info.group && lookup
      ? [{ key: 'album-edition', label: strings.album.edition, icon: <IconLayers size={16} />, onSelect: () => setEditing({ key: lookup, edition: info.edition, own: info.editionOwn }) }]
      : []),
  ];
  const tools =
    isDesktop() && target ? (
      <>
        <IconButton surface="overlay" label={matched ? strings.album.link : strings.album.linkFind} onClick={() => setFinding(target)}>
          <IconSearch size={18} />
        </IconButton>
        <Menu align="end" ariaLabel={strings.edit.menu} items={gear} trigger={<IconSettings size={18} />} triggerClassName={iconButtonClass({ surface: 'overlay' })} surface="overlay" />
      </>
    ) : undefined;
  return (
    <div className="mp-page">
      <PageNav backLabel={backLabel} onBack={onBack} />
      {info?.look && info.found && lookup && !seen ? (
        <Notice
          tone="warning"
          actions={
            <>
              <Button size="sm" onClick={() => void albumLookOk(lookup).then(() => setSeen(true), (e) => notify(lookupFailure(e), 'error'))}>
                {strings.look.right}
              </Button>
              <Button size="sm" variant="tonal" onClick={() => setComparing({ key: lookup, albumId: album.coverId })}>
                {strings.album.compare.menu}
              </Button>
              {info.on ? (
                <Button size="sm" variant="tonal" onClick={() => setFinding(target)}>
                  {strings.look.find}
                </Button>
              ) : undefined}
            </>
          }
        >
          {strings.album.unsure(strings.album.foundAs(info.found, info.foundArtist), reasonsOf(info.reasons).join(', '))}
        </Notice>
      ) : undefined}
      <LabelsProvider labels={ALBUM_WORDS}>
        <AlbumPage
          album={view}
          labels={kindWords}
          playing={playingHere && playback.engine.playing}
          onPlayPause={() => (playingHere ? playback.engine.toggle() : playback.playTracks(tracks, 0))}
          currentId={playback.current?.id}
          isPlaying={playback.engine.playing}
          onPlayTrack={(t) => {
            const i = tracks.findIndex((x) => x.id === t.id);
            if (playback.current?.id === t.id) playback.engine.toggle();
            else playback.playTracks(tracks, i);
          }}
          onPause={playback.engine.pause}
          onUnavailable={(t) => {
            const song = tracks.find((x) => x.id === t.id);
            if (song) missing.find({ path: song.path, name: song.title });
          }}
          actions={[...queueThem(tracks), ...addTo(tracks.map((t) => t.path))]}
          tools={tools}
          toolsLabel={strings.album.tools}
          saved={isSaved(saved, 'album', key)}
          onSavedChange={(on) => void setSaved('album', key, on).catch((e) => notify(strings.playlists.failed(String(e)), 'error'))}
          likedIds={liked}
          onTrackLikedChange={(t, on) => like(t.id, on)}
          rowActions={(t) => {
            const song = tracks.find((x) => x.id === t.id);
            if (song?.missing) return missing.menu({ path: song.path, name: song.title });
            // "Credits…" only for a song MusicBrainz credits someone for, on the edition its album was taken for.
            const listed = matched ? info?.listed?.find((l) => l.track === t.id) : undefined;
            const credits: MenuItem[] =
              listed && creditLines(listed).length > 0
                ? [{ key: 'credits', label: strings.album.credits.open, icon: <IconInfo size={16} />, onSelect: () => setCrediting({ title: song?.title ?? t.title, listed }) }]
                : [];
            // "Files…" for a song the library holds more than once: which copy plays, and where the others are.
            const others = song ? copiesOf.get(song.id) : undefined;
            const files: MenuItem[] =
              song && others?.length ? [{ key: 'files', label: strings.album.files.open, icon: <IconFile size={16} />, onSelect: () => setFiling({ title: song.title, files: [song, ...others] }) }] : [];
            return song ? [...queueThem([song]), ...addTo([song.path]), ...credits, ...files, ...editSong(song, setDetailing)] : [];
          }}
        />
      </LabelsProvider>
      <AlbumMore info={info} year={album.year} />
      <AlbumMatchDialog target={finding} onClose={() => setFinding(null)} />
      <CompareDialog
        target={comparing}
        onRight={() => {
          setSeen(true);
          setComparing(null);
        }}
        onOther={
          info?.on
            ? () => {
                setComparing(null);
                setFinding(target);
              }
            : undefined
        }
        onClose={() => setComparing(null)}
      />
      <CoverDialog target={covering} onClose={() => setCovering(null)} />
      <EditionDialog target={editing} onClose={() => setEditing(null)} />
      <CreditsDialog target={crediting} onClose={() => setCrediting(null)} />
      <SongFilesDialog target={filing} onClose={() => setFiling(null)} />
      <MusicEditDialog target={detailing} onClose={() => setDetailing(null)} />
    </div>
  );
}

/**
 * An artist's page: who it is, with what MusicBrainz says of them once they are surely known (`artistLookup.ts`), Play
 * and Shuffle, their albums by kind, then their songs that have no album.
 */
function OpenArtist({ artist, onOpenAlbum, onBack, onRenamed }: { artist: ArtistEntry; onOpenAlbum: (id: string) => void; onBack: () => void; onRenamed: (name: string) => void }) {
  const playback = usePlayback();
  const [detailing, setDetailing] = useState<MusicEditTarget | null>(null);
  const [finding, setFinding] = useState<string | null>(null);
  const [seen, setSeen] = useState(false);
  const notify = useNotify();
  const bigPicture = useBigPicture();
  const info = useArtistInfo(artist.name, useLibraryChanges());
  const person = info?.person ?? null;
  const known = person !== null && !info?.look;
  // With the songs of albums too little of which is here, the list is more than "Songs without an album".
  const looseLabel = artist.loose.some((t) => t.album.trim()) ? strings.music.otherSongs : strings.music.noAlbum;
  const albums = useMemo(() => [...artist.albums].sort((a, b) => (a.year ?? 9999) - (b.year ?? 9999) || a.title.localeCompare(b.title)), [artist]);
  const all = useMemo(() => [...albums.flatMap((a) => a.tracks), ...artist.loose], [albums, artist]);
  // Headings only when there is more than one kind (ux.md §6)
  const groups = useMemo(() => albumGroups(albums, info?.kinds ?? {}), [albums, info]);
  return (
    <div className="mp-page">
      <PageNav backLabel={strings.music.allArtists} onBack={onBack} />
      {info?.look && person && !seen ? (
        <Notice
          tone="warning"
          actions={
            <>
              <Button size="sm" onClick={() => void artistLookOk(artist.name).then(() => setSeen(true), (e) => notify(lookupFailure(e), 'error'))}>
                {strings.look.right}
              </Button>
              {info.on ? (
                <Button size="sm" variant="tonal" onClick={() => setFinding(artist.name)}>
                  {strings.look.find}
                </Button>
              ) : undefined}
            </>
          }
        >
          {strings.artist.unsure(person.name, personLine(person) ?? '', artistReasons(info.reasons).join(', '))}
        </Notice>
      ) : undefined}
      <TitleHeader
        title={artistName(artist.name)}
        overline={strings.music.artist}
        facts={[...artistDetails(info), strings.music.artistFacts(albums.length, artist.songs)]}
        posterShape="round"
        icon={<IconUser size={48} />}
        toolsLabel={strings.music.artistTools}
        tools={
          isDesktop() && artist.name && (!artist.shared || (info && !info.joint)) ? (
            <>
              {info && !info.joint ? (
                <IconButton surface="overlay" label={known ? strings.artist.link : strings.artist.linkFind} onClick={() => setFinding(artist.name)}>
                  <IconSearch size={18} />
                </IconButton>
              ) : undefined}
              {artist.shared ? undefined : (
                <IconButton surface="overlay" label={strings.edit.details} onClick={() => setDetailing({ kind: 'artist', key: artist.name, name: artist.name })}>
                  <IconEdit size={18} />
                </IconButton>
              )}
            </>
          ) : undefined
        }
        actions={
          <>
            <Button variant="primary" icon={<IconPlay />} onClick={() => playback.playTracks(all, 0)}>
              {strings.videos.play}
            </Button>
            <Button icon={<IconShuffle />} onClick={() => playback.playTracks(shuffled(all), 0)}>
              {strings.music.shuffle}
            </Button>
            {known && !bigPicture ? (
              <Button icon={<IconExternal />} onClick={() => void (blockedInBigPicture() || openArtistPage(artist.name).catch((e) => notify(strings.artist.pageFailed(String(e)), 'error')))}>
                {strings.artist.page}
              </Button>
            ) : undefined}
          </>
        }
      />
      {groups.map(([group, list]) => {
        const label = groups.length > 1 ? strings.artist.groups[group] : strings.music.albums;
        return (
          <section key={group} className="mp-section" aria-label={label}>
            <h3 className="mp-heading-sm">{label}</h3>
            <AlbumsGrid albums={list} label={label} onOpen={onOpenAlbum} />
          </section>
        );
      })}
      {artist.loose.length > 0 && (
        <section className="mp-section" aria-label={looseLabel}>
          <h3 className="mp-heading-sm">{looseLabel}</h3>
          <SongsList songs={artist.loose} label={looseLabel} />
        </section>
      )}
      <ArtistMatchDialog name={finding} onClose={() => setFinding(null)} />
      <MusicEditDialog target={detailing} onClose={() => setDetailing(null)} onSaved={(words) => onRenamed(words.name)} />
    </div>
  );
}

/**
 * Music: the library's songs, albums and artists. Two lines of controls, each kind with a shape of its own
 * (ux.md §6): the search, a field across the page, with Add a folder / Add files as bare icons at its end; under
 * it the views as chips, and the sort as a quiet menu at the end.
 */
export function MusicPage({ library }: { library: Library }) {
  const playback = usePlayback();
  const [view, setView] = useRemembered<MusicView>('pastelmedia_music_view', 'albums', (v) => MUSIC_VIEWS.includes(v as MusicView));
  const [sorts, setSorts] = useRemembered<Record<MusicView, MusicSort>>('pastelmedia_music_sort', DEFAULT_SORTS, (v) => !!v && typeof v === 'object');
  const [query, setQuery] = useState('');
  const [opened, setOpened] = useState<Opened[]>([]);
  const leaving = usePlaces(opened.length);
  const sort = MUSIC_SORTS.includes(sorts[view]) ? sorts[view] : 'az';
  // The history is only read once something asks for it: the "Recently played" order.
  const history = useHistory(sort === 'played');
  const { albumShare } = useSettings();
  const names = useArtistNames(useLibraryChanges());
  const built = useMemo(() => buildMusic({ tracks: library.tracks, albums: library.albums }, albumShare), [library.tracks, library.albums, albumShare]);
  const index = useMemo(() => withOtherNames(built, names), [built, names]);
  const found = useMemo(() => searchMusic(index, query), [index, query]);
  // What comes closest is shown the closest first, whatever the order in use.
  const songs = useMemo(() => (found.close ? found.songs : sortSongs(found.songs, sort, history)), [found, sort, history]);
  const albums = useMemo(() => (found.close ? found.albums : sortAlbums(found.albums, sort, history)), [found, sort, history]);
  const artists = useMemo(() => (found.close ? found.artists : sortArtists(found.artists, sort, history)), [found, sort, history]);

  const suggestions = useMemo<ComboboxOption[]>(
    () =>
      suggestMusic(index, query).map((s) => ({
        id: `${s.kind}:${s.id}`,
        label: s.kind === 'artist' ? artistName(s.label) : s.label,
        detail: (s.other ? strings.artist.alsoNamed(s.other) : s.detail) || undefined,
        group: strings.music.kinds[s.kind],
        icon: s.kind === 'artist' ? <IconUser size={16} /> : <IconMusic size={16} />,
      })),
    [index, query],
  );
  const openedAlbum = (id: string): Opened => ({ kind: 'album', id, song: index.albums.find((a) => a.id === id)?.tracks[0]?.id });
  const pick = (option: ComboboxOption) => {
    const at = option.id.indexOf(':');
    const [kind, id] = [option.id.slice(0, at), option.id.slice(at + 1)];
    if (kind === 'song') {
      const queue = index.albumOf.get(id)?.tracks ?? index.songs;
      playback.playTracks(queue, queue.findIndex((t) => t.id === id));
      return;
    }
    setQuery('');
    leaving();
    setOpened([kind === 'artist' ? { kind, id } : openedAlbum(id)]);
  };

  // Going back to the lists puts the focus on the tile that was opened, so a keyboard user keeps their place.
  const returnTo = useRef<string | null>(null);
  const open = (o: Opened) => {
    if (opened.length === 0) returnTo.current = o.id;
    leaving();
    setOpened((list) => [...list, o]);
  };
  const back = () => setOpened((list) => list.slice(0, -1));
  useEffect(() => {
    if (opened.length > 0 || returnTo.current === null) return;
    const id = returnTo.current;
    returnTo.current = null;
    document.querySelector<HTMLElement>(`[data-tile-id="${CSS.escape(id)}"]`)?.focus();
  }, [opened]);

  if (library.tracks.length === 0) {
    return (
      <Nothing size="page" icon={<IconMusic />} title={strings.empty.music} action={<AddButtons preset="music" primary />}>
        {strings.pages.music.empty}
      </Nothing>
    );
  }

  const top = opened.at(-1);
  if (top?.kind === 'album') {
    const album = albumStillOpen(index, top);
    const from = opened.at(-2);
    const artist = from?.kind === 'artist' ? index.artists.find((a) => a.id === from.id) : undefined;
    if (album) return <OpenAlbum key={album.id} album={album} backLabel={artist ? artistName(artist.name) : strings.music.allAlbums} onBack={back} copiesOf={index.copiesOf} />;
  }
  if (top?.kind === 'artist') {
    const artist = index.artists.find((a) => a.id === top.id) ?? index.artists.find((a) => a.id === top.was);
    const renamed = (name: string) => setOpened((list) => list.map((o) => (o === top ? { ...o, id: artistId(name), was: artist?.id } : o)));
    if (artist) return <OpenArtist artist={artist} onOpenAlbum={(id) => open(openedAlbum(id))} onBack={back} onRenamed={renamed} />;
  }

  const count = view === 'songs' ? songs.length : view === 'albums' ? albums.length : artists.length;
  // A shelf (ux.md §6, the restyle): every control at the top, the covers or the songs below, with no cards (2026-12-23).
  return (
    <BrowseLayout
      bare
      label={strings.music.views[view]}
      toolbar={
        <Toolbar label={strings.music.controls} className="mp-toolbar">
          <FilterChips options={VIEW_OPTIONS} value={view} onChange={setView} ariaLabel={strings.music.viewsLabel} />
          <ToolbarSpacer />
          {view !== 'songs' ? <TileSizeSlider /> : undefined}
          <SortMenu orders={MUSIC_SORTS} labels={strings.music.sorts} value={sort} onChange={(value) => setSorts({ ...sorts, [view]: value })} />
          <Combobox
            variant="search"
            className="mp-search"
            value={query}
            onChange={setQuery}
            suggestions={suggestions}
            onPick={pick}
            placeholder={strings.music.search}
          />
          <AddButtons preset="music" icons />
        </Toolbar>
      }
    >
      {found.close && count > 0 ? (
        <div className="mp-found mp-found--over">
          <p className="mp-found-count" role="status">
            {strings.music.closest(query.trim())}
          </p>
        </div>
      ) : null}
      {count === 0 ? (
        <Nothing size="page" icon={<IconSearch />} title={strings.music.nothingFound(query.trim())} />
      ) : view === 'songs' ? (
        <SongsList songs={songs} label={strings.music.views.songs} bare />
      ) : view === 'albums' ? (
        <AlbumsGrid albums={albums} onOpen={(id) => open(openedAlbum(id))} />
      ) : (
        <TitleGrid shape="round" aria-label={strings.music.views.artists}>
          {artists.map((a) => (
            <TitleTile
              key={a.id}
              shape="round"
              title={artistName(a.name)}
              subtitle={strings.music.artistFacts(a.albums.length, a.songs)}
              icon={<IconUser size={28} />}
              data-tile-id={a.id}
              onClick={() => open({ kind: 'artist', id: a.id })}
            />
          ))}
        </TitleGrid>
      )}
    </BrowseLayout>
  );
}
