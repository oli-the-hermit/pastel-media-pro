import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
  IconSearch, IconBookmark, BrowseLayout, Button, Combobox, FilterChips, FilterMenu, FilterToggle, IconButton, IconChevronDown, IconFileVideo, IconLayers, IconMonitor, IconPlus, IconTag, IconUser, IconWarning,
  MediaBadge, MediaRow, Menu, SegmentedControl, TextButton, TitleGrid, Toolbar, ToolbarDivider, ToolbarGroup, type ComboboxOption,
} from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { setClipKind } from './corrections';
import { useHistory } from './history';
import { AddButtons } from './LibraryFolders';
import { Nothing, Reading } from './States';
import { EMPTY_LIBRARY, usePosters, type LibSeries, type LibVideo, type Library } from './library';
import { matcher } from './listing';
import { collectionsOf, countsOf, labelsOf, titlesWith, useOrganise, type OrgTitle } from './organise';
import { OrganisedTile } from './OrganisedPage';
import { useOrganiseDialogs } from './OrganiseDialogs';
import { SelectButton, SelectionActions, useSelecting } from './Selecting';
import { LookDialog } from './LookDialog';
import { refreshOnline, useOnline, usePeople } from './online';
import { useRemembered } from './remember';
import { SortMenu } from './SortMenu';
import { TileSizeSlider } from './TileSizeSlider';
import { FILTER_KEYS, NO_FILTERS, NO_VIEW, anyFilter, filterOptions, narrow, offered, restoreView, type FilterKey, type ShelfView } from './browse';
import {
  CLIP_KINDS, SERIES_SORTS, STREAMING_SECTIONS, VIDEO_SORTS, categoriesIn, clipKindsIn, inCategory, searchEpisodes, searchStreaming, shelve, sortSeries,
  sortVideos, suggestStreaming, withPeople, type AlsoBy, type Category, type StreamingSection, type VideoSort,
} from './streaming';
import { StreamingHome, type OpenTitle } from './StreamingHome';
import { PageNav } from './PageNav';
import { useLatest } from './steady';
import { pageScroller, useTitles } from './useTitles';
import { filmSaved, isSaved, seriesKey, useSaved } from './saved';
import { CastCard, EpisodeTile, SeriesGrid, VideoGrid } from './VideoPages';
import { WatchlistTile } from './WatchlistPages';
import { useWatchlists } from './watchlists';
import { useWatchlistDialogs } from './WatchlistActions';

type Shelf = 'movies' | 'series' | 'clips';

const SECTIONS = STREAMING_SECTIONS.map((value) => ({ value, label: strings.streaming.views[value].label }));
const DEFAULT_SORTS: Record<Shelf, VideoSort> = { movies: 'az', series: 'az', clips: 'az' };
const SHELVES: Shelf[] = ['movies', 'series', 'clips'];
const isShelf = (section: StreamingSection): section is Shelf => (SHELVES as StreamingSection[]).includes(section);
type Logo = keyof typeof strings.browse.pictureLogos;

/** How the shelves were last narrowed, kept on this device: each shelf's own view. (What was watched was a filter too until 2026-12-09.) */
interface Views {
  shelves: Record<Shelf, ShelfView>;
}

/** What was kept, read by this version (browse.ts `restoreView`). */
function restoreViews(value: unknown): Views {
  const kept = (value && typeof value === 'object' ? value : {}) as { shelves?: Record<string, unknown> };
  const shelves = kept.shelves && typeof kept.shelves === 'object' ? kept.shelves : {};
  return { shelves: Object.fromEntries(SHELVES.map((shelf) => [shelf, restoreView(shelves[shelf])])) as Record<Shelf, ShelfView> };
}
/** Back, from a title's page: where it was opened. */
const BACK: Record<StreamingSection, string> = {
  home: strings.videos.backHome,
  movies: strings.videos.allMovies,
  series: strings.videos.allSeries,
  clips: strings.videos.allClips,
  collections: strings.streaming.views.collections.label,
  watchlists: strings.streaming.views.watchlists.label,
};

/** Titles that want a person's look, when there are any: an icon beside what acts on the library, and its dialog. */
function useLook() {
  const online = useOnline();
  const [open, setOpen] = useState(false);
  const n = online?.tmdbKey ? online.look : 0;
  return {
    button:
      n > 0 ? (
        <IconButton label={strings.look.open(n)} surface={0} onClick={() => setOpen(true)}>
          <IconWarning size={18} />
        </IconButton>
      ) : undefined,
    dialog: (
      <LookDialog
        open={open}
        onClose={() => {
          setOpen(false);
          void refreshOnline();
        }}
      />
    ),
  };
}

/**
 * Streaming (D15): films, series and clips. Its sections are Home (a banner and rows of suggestions) and the three
 * shelves. Home is a showcase: the sections, then the search with Add a folder / Add files as bare icons at its end,
 * over its banner and rows. A shelf is in two cards (ux.md §6, the restyle): the toolbar card holds the sections and
 * the categories (or the kinds of clip) as tabs, then what was watched as chips, Saved and a chip per filter, the
 * tile size, the sort, the search and what acts on the library; the content card holds the tiles. How a shelf was
 * narrowed is kept between visits, like its sort. The search looks through all three shelves: on Home it lists
 * what it finds of each (and the episodes it finds by their own name), on a shelf it narrows that shelf.
 */
export function StreamingPage({ library }: { library: Library | null }) {
  const [section, setSection] = useState<StreamingSection>('home');
  const [query, setQuery] = useState('');
  const [kept, setKept] = useRemembered<unknown>('pastelmedia_streaming_view', null);
  const views = useMemo(() => restoreViews(kept), [kept]);
  /** Changes how one shelf is narrowed. */
  const setView = (shelf: Shelf, change: Partial<ShelfView>) => setKept({ ...views, shelves: { ...views.shelves, [shelf]: { ...views.shelves[shelf], ...change } } });
  const view = isShelf(section) ? views.shelves[section] : NO_VIEW;
  const saved = useSaved();
  const [sorts, setSorts] = useRemembered<Record<Shelf, VideoSort>>('pastelmedia_streaming_sort', DEFAULT_SORTS, (v) => !!v && typeof v === 'object');
  const [hero, setHero] = useState(0);
  const history = useHistory(library != null);
  // What wants a look changes with the library.
  useEffect(() => {
    if (library) void refreshOnline();
  }, [library]);
  const shelves = useMemo(() => shelve(library ?? EMPTY_LIBRARY, history), [library, history]);
  const selectingStop = useRef<() => void>(() => {});
  const viewsNow = useRef(views);
  viewsNow.current = views;
  // A title's section and category are links under its name: the shelf on that category and nothing else, so the
  // title is surely there. Back from the shelf undoes it: the section that was open, and the shelf as it was.
  const toShelf = useLatest((shelf: Shelf, to: string) => {
    const [was, wasView] = [section, views.shelves[shelf]];
    selectingStop.current();
    setQuery('');
    setKept({ shelves: { ...views.shelves, [shelf]: { ...NO_VIEW, category: to } } });
    setSection(shelf);
    return () => {
      setKept({ shelves: { ...viewsNow.current.shelves, [shelf]: wasView } });
      setSection(was);
    };
  });
  // A title's page closes with the focus back on the tile that opened it, so a keyboard user keeps their place.
  const stack = useTitles({ library, shelves, history, backLabel: BACK[section], toShelf });
  // Each section keeps its place while the app runs (ux.md §6, 2026-12-10): how far it was scrolled is noted when
  // another is chosen and put back on return; choosing the section that is open goes to its top.
  const places = useRef<Partial<Record<StreamingSection, number>>>({});
  const place = useRef<number | null>(null);
  const choose = (to: StreamingSection) => {
    places.current[section] = pageScroller()?.scrollTop ?? 0;
    place.current = to === section ? 0 : (places.current[to] ?? 0);
    if (to === section) {
      const main = pageScroller();
      if (main) main.scrollTop = 0;
    } else {
      // Somewhere new: Forward has nothing to return to any more, as after opening a page.
      stack.forget();
    }
    setSection(to);
  };
  useLayoutEffect(() => {
    const to = place.current;
    if (to === null) return;
    place.current = null;
    const main = pageScroller();
    if (main) main.scrollTop = to;
  }, [section]);
  const { openPerson } = stack;
  // Titles are found by their people too: by a director, or someone of the cast; and by the person's own labels and collections.
  const people = usePeople(query);
  const org = useOrganise();
  const ownOfVideo = useMemo(() => (v: LibVideo) => ({ label: labelsOf(org, { video: v }), collection: collectionsOf(org, { video: v }).map((c) => c.name) }), [org]);
  const ownOfSeries = useMemo(() => (s: LibSeries) => ({ label: labelsOf(org, { series: s }), collection: collectionsOf(org, { series: s }).map((c) => c.name) }), [org]);
  const also = useMemo<AlsoBy | undefined>(() => {
    if (org.tags.length + org.members.length === 0) return undefined;
    const words = (own: { label: string[]; collection: string[] }) => [...own.label, ...own.collection].join(' ');
    return { video: (v) => words(ownOfVideo(v)), series: (s) => words(ownOfSeries(s)) };
  }, [org, ownOfVideo, ownOfSeries]);
  const found = useMemo(() => withPeople(searchStreaming(shelves, query, also), shelves, people), [shelves, query, people, also]);

  const orders = section === 'series' ? SERIES_SORTS : VIDEO_SORTS;
  const sort = isShelf(section) && orders.includes(sorts[section]) ? sorts[section] : 'az';
  // The categories of the shelf that is open. One whose last title is gone shows everything again.
  const tabs = useMemo(() => (section === 'movies' ? categoriesIn(shelves.films) : section === 'series' ? categoriesIn(shelves.series) : []), [section, shelves]);
  const asked = (section === 'movies' || section === 'series' ? view.category : 'all') as Category;
  const category = tabs.includes(asked) ? asked : 'all';
  // Clips have their kinds where films have their categories: only the kinds some clip is of.
  const kinds = useMemo(() => clipKindsIn(shelves.clips), [shelves]);
  const kind = section === 'clips' ? kinds.find((k) => k === view.category) ?? 'all' : 'all';
  const notify = useNotify();
  // What the open shelf has before Saved and its filters: found, of the category (or the kind of clip).
  const ofShelf = useMemo(
    () => ({
      films: inCategory(found.films, section === 'movies' ? category : 'all'),
      clips: kind === 'all' ? found.clips : found.clips.filter((c) => c.clipKind === kind),
      series: inCategory(found.series, section === 'series' ? category : 'all'),
    }),
    [found, section, category, kind],
  );
  // Only what was saved, on the shelf that asks for it; how many that is says whether the chip is worth showing.
  const savedOf = useMemo(
    () => ({
      films: ofShelf.films.filter((v) => filmSaved(saved, v)),
      clips: ofShelf.clips.filter((v) => filmSaved(saved, v)),
      series: ofShelf.series.filter((s) => isSaved(saved, 'series', seriesKey(s))),
    }),
    [ofShelf, saved],
  );
  const savedCount = section === 'movies' ? savedOf.films.length : section === 'series' ? savedOf.series.length : section === 'clips' ? savedOf.clips.length : 0;
  const listed = useMemo(
    () => ({
      films: section === 'movies' && view.saved ? savedOf.films : ofShelf.films,
      clips: section === 'clips' && view.saved ? savedOf.clips : ofShelf.clips,
      series: section === 'series' && view.saved ? savedOf.series : ofShelf.series,
    }),
    [ofShelf, savedOf, section, view.saved],
  );
  // The filters of the open shelf: what they offer for what is listed, and what of the chosen is still offered.
  const asking = view.filters;
  const choices = useMemo(
    () =>
      section === 'series'
        ? filterOptions(listed.series, asking, ownOfSeries)
        : filterOptions(section === 'movies' ? listed.films : section === 'clips' ? listed.clips : [], asking, ownOfVideo),
    [listed, section, asking, ownOfVideo, ownOfSeries],
  );
  const chosen = useMemo(() => offered(asking, choices), [asking, choices]);
  const films = useMemo(() => sortVideos(narrow(listed.films, section === 'movies' ? chosen : NO_FILTERS, ownOfVideo), sort, history), [listed, chosen, section, sort, history, ownOfVideo]);
  const clips = useMemo(() => sortVideos(narrow(listed.clips, section === 'clips' ? chosen : NO_FILTERS, ownOfVideo), sort, history), [listed, chosen, section, sort, history, ownOfVideo]);
  const series = useMemo(() => sortSeries(narrow(listed.series, section === 'series' ? chosen : NO_FILTERS, ownOfSeries), sort, history), [listed, chosen, section, sort, history, ownOfSeries]);

  // Several titles of the open shelf can be ticked, to act on them together.
  const shown = useMemo<OrgTitle[]>(
    () => (section === 'movies' ? films.map((video) => ({ video })) : section === 'clips' ? clips.map((video) => ({ video })) : section === 'series' ? series.map((s) => ({ series: s })) : []),
    [section, films, clips, series],
  );
  const selecting = useSelecting(shown);
  selectingStop.current = selecting.stop;

  const titles = useMemo(() => suggestStreaming(shelves, query), [shelves, query]);
  // The person's own labels and collections, found by their names: each opens its page.
  const yours = useMemo(() => {
    const match = matcher(query);
    if (!match || org.labels.length + org.collections.length === 0) return [];
    const counts = countsOf(org, shelves);
    return [
      ...org.labels.filter((l) => match(l.name)).slice(0, 4).map((l) => ({ id: `label:${l.name}`, label: l.name, detail: strings.organise.labelDetail(counts.labels.get(l.name) ?? 0), icon: <IconTag size={16} /> })),
      ...org.collections.filter((c) => match(c.name)).slice(0, 4).map((c) => ({ id: `collection:${c.id}`, label: c.name, detail: strings.organise.collectionDetail(counts.collections.get(c.id) ?? 0), icon: <IconLayers size={16} /> })),
    ];
  }, [org, shelves, query]);
  const art = usePosters(
    useMemo(() => [...titles.map((t) => t.picture), ...people.slice(0, 4).map((p) => p.face)], [titles, people]),
    'tile',
  );
  const suggestions = useMemo<ComboboxOption[]>(
    () => [
      ...titles.map((s, i) => ({
        id: s.kind === 'episode' ? `episode:${s.series}\n${s.id}` : `${s.kind}:${s.id}`,
        label: s.label || strings.videos.unknownSeries,
        detail: s.detail || undefined,
        group: strings.streaming.kinds[s.kind],
        icon: s.kind === 'series' ? <IconMonitor size={16} /> : <IconFileVideo size={16} />,
        picture: art[i] ?? null,
      })),
      ...people.slice(0, 4).map((p, i) => ({
        id: `person:${p.id}`,
        label: p.name,
        detail: strings.videos.titles(p.films.length + p.series.length),
        group: strings.streaming.people,
        icon: <IconUser size={16} />,
        picture: art[titles.length + i] ?? null,
      })),
      ...yours.map((y) => ({ ...y, group: strings.streaming.yours })),
    ],
    [titles, people, art, yours],
  );

  // A series is kept by its key: its id is its place in the list, which changes with the library.
  const keyOf = (id: string) => shelves.series.find((s) => s.id === id)?.key ?? id;
  const open: OpenTitle = (title, tileId) => stack.open(title.kind === 'series' ? { kind: 'series', id: keyOf(title.id) } : title, tileId);

  const pick = (option: ComboboxOption) => {
    const at = option.id.indexOf(':');
    setQuery('');
    const id = option.id.slice(at + 1);
    const someone = option.id.startsWith('person:') ? people.find((p) => String(p.id) === id) : undefined;
    if (someone) {
      openPerson(someone);
      return;
    }
    if (option.id.startsWith('label:')) return stack.openLabel(id);
    if (option.id.startsWith('collection:')) return stack.openCollection(Number(id));
    if (option.id.startsWith('episode:')) {
      // An episode opens on its own page, over its series'.
      const [series, episode] = id.split('\n');
      stack.open({ kind: 'series', id: series, episode });
      return;
    }
    stack.open(option.id.slice(0, at) === 'series' ? { kind: 'series', id: keyOf(id) } : { kind: 'video', id });
  };
  const episodes = useMemo(() => (section === 'home' ? searchEpisodes(shelves, query) : []), [section, shelves, query]);

  // The person's own collections (the pinned ones first) and watchlists: two sections, moved here from the Library (2026-12-09).
  const look = useLook();
  const watchlists = useWatchlists();
  const watchlistDialogs = useWatchlistDialogs();
  const organise = useOrganiseDialogs();

  if (!library) return <Reading size="page">{strings.library.reading}</Reading>;

  if (stack.view) return <>{stack.view}</>;

  const searching = query.trim() !== '';
  const nothing = <Nothing size="page" icon={<IconSearch />} title={strings.streaming.nothingFound(query.trim())} />;
  const openVideo = (v: { id: string }) => open({ kind: 'video', id: v.id }, v.id);
  const openSeries = (s: { id: string }) => open({ kind: 'series', id: s.id }, s.id);
  const filmsGrid = <VideoGrid videos={films} history={history} label={strings.streaming.views.movies.label} onOpen={openVideo} selecting={selecting} />;
  const seriesGrid = <SeriesGrid series={series} history={history} label={strings.streaming.views.series.label} onOpen={openSeries} selecting={selecting} />;
  const clipsGrid = <VideoGrid videos={clips} history={history} label={strings.streaming.views.clips.label} onOpen={openVideo} selecting={selecting} shape="wide" />;
  // The kind of the clips that are ticked: said for them all at once.
  const kindMenu =
    section === 'clips' && selecting.titles.length > 0 ? (
      <Menu
        align="end"
        ariaLabel={strings.clips.setKind}
        triggerClassName="mp-sort mp-bar-menu"
        trigger={
          <>
            {strings.clips.setKind}
            <IconChevronDown size={16} />
          </>
        }
        items={[...CLIP_KINDS.map((k) => ({ key: k as string, label: strings.clips.one[k] })), { key: 'none', label: strings.clips.notSaid }].map((item) => ({
          ...item,
          onSelect: () => {
            const paths = selecting.titles.flatMap((t) => (t.video ? [t.video.path] : []));
            void setClipKind(paths, item.key === 'none' ? null : (item.key as (typeof CLIP_KINDS)[number])).then(() => notify(strings.clips.kindSet(paths.length), 'success'), (e) => notify(strings.playlists.failed(String(e)), 'error'));
          },
        }))}
      />
    ) : undefined;

  let content;
  if (section === 'home' && library.movies.length === 0 && library.series.length === 0) {
    // A library with music only: Home says what will show here, like the shelves do.
    content = <Nothing size="page" icon={<IconFileVideo />} title={strings.empty.home}>{strings.streaming.views.home.empty}</Nothing>;
  } else if (section === 'home' && !searching) {
    content = (
      <StreamingHome
        shelves={shelves}
        history={history}
        hero={hero}
        onHero={setHero}
        onOpen={open}
        onSaga={stack.openSaga}
        onCollection={(id) => stack.openCollection(id)}
        onSeeAll={(to, how) => {
          // The whole of that shelf, in the row's order or on its category.
          setKept({ shelves: { ...views.shelves, [to]: { ...NO_VIEW, category: how.category ?? 'all' } } });
          if (how.sort) setSorts({ ...sorts, [to]: how.sort });
          setSection(to);
        }}
      />
    );
  } else if (section === 'home') {
    // A search on Home lists what it finds on each shelf.
    const parts = [
      { key: 'film', count: films.length, grid: filmsGrid },
      { key: 'series', count: series.length, grid: seriesGrid },
      { key: 'clip', count: clips.length, grid: clipsGrid },
    ] as const;
    const faces = people.length > 0 && (
      <MediaRow key="people" title={strings.streaming.people}>
        {people.map((p) => (
          <CastCard key={p.id} person={{ ...p, role: strings.videos.titles(p.films.length + p.series.length) }} onOpen={openPerson} />
        ))}
      </MediaRow>
    );
    const named = episodes.length > 0 && (
      <MediaRow key="episodes" title={strings.streaming.kinds.episode}>
        {episodes.map(({ series: show, episode }) => (
          <EpisodeTile
            key={episode.path}
            episode={episode}
            history={history}
            current={false}
            of={show.title || strings.videos.unknownSeries}
            data-tile-id={`episode:${episode.id}`}
            onOpen={() => stack.open({ kind: 'series', id: seriesKey(show), episode: episode.path }, `episode:${episode.id}`)}
          />
        ))}
      </MediaRow>
    );
    const block = (p: (typeof parts)[number]) => (
      <section key={p.key} className="mp-section" aria-label={strings.streaming.kinds[p.key]}>
        <h2 className="mp-heading-sm">{strings.streaming.kinds[p.key]}</h2>
        {p.grid}
      </section>
    );
    // Films and series, then the episodes found by their own name, then clips.
    const [filmsAndSeries, clipsOnly] = [parts.filter((p) => p.count > 0 && p.key !== 'clip'), parts.filter((p) => p.count > 0 && p.key === 'clip')];
    content = parts.some((p) => p.count > 0) || episodes.length > 0 ? [faces, ...filmsAndSeries.map(block), named, ...clipsOnly.map(block)] : nothing;
  } else if (isShelf(section)) {
    const [all, count, grid] =
      section === 'movies' ? [shelves.films.length, films.length, filmsGrid] : section === 'series' ? [shelves.series.length, series.length, seriesGrid] : [shelves.clips.length, clips.length, clipsGrid];
    content = all === 0 ? <Nothing size="page" icon={section === 'series' ? <IconMonitor /> : <IconFileVideo />} title={strings.empty[section]}>{strings.streaming.views[section].empty}</Nothing> : count === 0 ? nothing : grid;
  }

  const lists = section === 'collections' || section === 'watchlists';
  // On Collections and Watchlists the search narrows the tiles by their names.
  const match = matcher(query);
  const named = (name: string) => !match || match(name);
  if (section === 'collections') {
    const collections = [...org.collections].sort((a, b) => Number(b.pinned) - Number(a.pinned));
    const found = collections.filter((c) => named(c.name));
    content =
      collections.length === 0 ? (
        <Nothing size="page"
          icon={<IconLayers />}
          title={strings.empty.collections}
          action={
            <Button variant="primary" icon={<IconPlus />} onClick={organise.newCollection}>
              {strings.organise.newCollection}
            </Button>
          }
        >
          {strings.organise.noCollections}
        </Nothing>
      ) : found.length === 0 ? (
        nothing
      ) : (
        <TitleGrid shape="poster" aria-label={strings.streaming.views.collections.label}>
          {found.map((c) => (
            <OrganisedTile key={c.id} icon="collection" name={c.name} pinned={c.pinned} titles={titlesWith(org, shelves, { collection: c.id })} id={`collection:${c.id}`} onOpen={() => stack.openCollection(c.id)} />
          ))}
        </TitleGrid>
      );
  } else if (section === 'watchlists') {
    const found = watchlists.filter((w) => named(w.name));
    content =
      watchlists.length === 0 ? (
        <Nothing size="page"
          icon={<IconBookmark />}
          title={strings.empty.watchlists}
          action={
            <Button variant="primary" icon={<IconPlus />} onClick={() => watchlistDialogs.create()}>
              {strings.watchlists.new}
            </Button>
          }
        >
          {strings.watchlists.none}
        </Nothing>
      ) : found.length === 0 ? (
        nothing
      ) : (
        <TitleGrid aria-label={strings.streaming.views.watchlists.label}>
          {found.map((w) => (
            <WatchlistTile key={w.id} list={w} shelves={shelves} onOpen={() => stack.openWatchlist(w.id)} />
          ))}
        </TitleGrid>
      );
  }

  // The first line, the same in every section (ux.md §6, 2026-12-09): the sections, the search in the middle, then the
  // sort and the bare icons in two groups (what acts on the titles shown; what adds to the library).
  const sections = (
    <SegmentedControl
      options={SECTIONS}
      value={section}
      onChange={(to) => {
        // A selection is of one shelf.
        selecting.stop();
        choose(to);
      }}
      ariaLabel={strings.streaming.viewsLabel}
    />
  );
  const search = (
    <Combobox
      variant="search"
      className="mp-search"
      value={query}
      onChange={setQuery}
      suggestions={lists ? [] : suggestions}
      onPick={pick}
      placeholder={section === 'collections' ? strings.streaming.searchCollections : section === 'watchlists' ? strings.streaming.searchWatchlists : strings.streaming.search}
    />
  );
  // New collection or New watchlist, once there is one (before that the empty grid offers it).
  const make =
    section === 'collections' && org.collections.length > 0 ? (
      <IconButton label={strings.organise.newCollection} surface={0} onClick={organise.newCollection}>
        <IconPlus size={20} />
      </IconButton>
    ) : section === 'watchlists' && watchlists.length > 0 ? (
      <IconButton label={strings.watchlists.new} surface={0} onClick={() => watchlistDialogs.create()}>
        <IconPlus size={20} />
      </IconButton>
    ) : undefined;
  const select = isShelf(section) && shown.length > 0 ? <SelectButton selecting={selecting} /> : undefined;
  const acting = make || select || look.button;
  const first = (
    <div className="mp-toolbar-line mp-toolbar-line--centred">
      <div className="mp-toolbar-start">
        {/* Back is live after a link led here from a title's page; Forward after a Back (ux.md §6, 2026-12-10). */}
        <PageNav bare backLabel={stack.rootBack?.name} onBack={stack.rootBack?.run} onForward={stack.forward} />
        {sections}
      </div>
      <div className="mp-toolbar-search">{search}</div>
      <div className="mp-toolbar-end">
        {isShelf(section) ? <SortMenu orders={orders} labels={strings.streaming.sorts} value={sort} onChange={(order) => setSorts({ ...sorts, [section]: order })} /> : undefined}
        {acting ? (
          <>
            <ToolbarGroup>
              {make}
              {select}
              {look.button}
            </ToolbarGroup>
            <ToolbarDivider />
          </>
        ) : undefined}
        <AddButtons preset="movies" icons />
      </div>
    </div>
  );

  // Home is a showcase (ux.md §6, the restyle): its banner and rows are the page, under the first line.
  if (section === 'home') {
    return (
      <div className="mp-streaming">
        <div className="mp-page-controls mp-toolbar-lines">{first}</div>
        {content}
        {look.dialog}
      </div>
    );
  }
  if (lists) {
    return (
      <>
        <BrowseLayout label={strings.streaming.views[section].label} toolbar={<div className="mp-toolbar-lines">{first}</div>}>
          {content}
        </BrowseLayout>
        {look.dialog}
      </>
    );
  }

  // A shelf: under the first line its categories (or the kinds of clip) as chips, then Saved and a chip per filter,
  // the tile size at the end; the tiles in the content card.
  const categories =
    (section === 'movies' || section === 'series') && tabs.length > 0 ? (
      <FilterChips
        options={[
          { value: 'all', label: strings.streaming.allCategories },
          ...tabs.map((c) => ({ value: c, label: c === 'all' ? strings.streaming.allCategories : strings.streaming.categories[c] })),
        ]}
        value={category}
        onChange={(c: Category) => setView(section, { category: c })}
        ariaLabel={strings.streaming.categoriesLabel}
      />
    ) : section === 'clips' && kinds.length > 0 ? (
      <FilterChips
        options={[{ value: 'all', label: strings.clips.all }, ...kinds.map((k) => ({ value: k as string, label: strings.clips.kinds[k] }))]}
        value={kind}
        onChange={(k: string) => setView('clips', { category: k })}
        ariaLabel={strings.clips.kindsLabel}
      />
    ) : undefined;
  // Each resolution with its logo before its words.
  const optionsOf = (key: FilterKey) =>
    key === 'picture' ? choices[key].map((o) => ({ ...o, icon: <MediaBadge>{strings.browse.pictureLogos[o.value as Logo] ?? o.label}</MediaBadge> })) : choices[key];
  return (
    <>
      <BrowseLayout
        label={strings.streaming.views[section].label}
        toolbar={
          <div className="mp-toolbar-lines">
            {first}
            <Toolbar label={strings.streaming.controls} className="mp-toolbar">
              {categories}
              {savedCount > 0 || view.saved ? (
                <FilterToggle label={strings.browse.saved} count={savedCount} pressed={view.saved} onChange={(on) => setView(section, { saved: on })} />
              ) : undefined}
              {FILTER_KEYS.filter((key) => choices[key].length > 0).map((key: FilterKey) => (
                <FilterMenu
                  key={key}
                  label={strings.browse.filters[key]}
                  options={optionsOf(key)}
                  value={chosen[key]}
                  onChange={(values) => setView(section, { filters: { ...chosen, [key]: values } })}
                />
              ))}
              {anyFilter(chosen) || view.saved ? (
                <TextButton aria-label={strings.browse.clearFilters} onClick={() => setView(section, { saved: false, filters: NO_FILTERS })}>
                  {strings.browse.clear}
                </TextButton>
              ) : undefined}
              <ToolbarGroup className="mp-toolbar-tail">
                <TileSizeSlider />
              </ToolbarGroup>
            </Toolbar>
          </div>
        }
      >
        {content}
      </BrowseLayout>
      <SelectionActions selecting={selecting} more={kindMenu} />
      {look.dialog}
    </>
  );
}
