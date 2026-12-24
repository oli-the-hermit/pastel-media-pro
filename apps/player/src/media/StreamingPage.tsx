import { useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import {
  IconSearch, IconBookmark, BrowseLayout, Button, Combobox, IconChevronDown, IconFileVideo, IconFilm, IconHome, IconLayers, IconListPlay, IconMonitor, IconPlay, IconPlus, IconSeries, IconShuffle, IconTag, IconUser,
  IconVideoTall, MediaRow, Menu, SegmentedControl, TitleGrid, Toolbar, type ComboboxOption, type SegmentedOption,
} from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { InTopBar, usePartsInTopBar } from '../shell/topBarParts';
import { strings } from '../strings';
import { setClipKind } from './corrections';
import { useHistory } from './history';
import { Nothing, Reading } from './States';
import { EMPTY_LIBRARY, usePosters, type LibSeries, type LibVideo, type Library } from './library';
import { matcher, shuffled } from './listing';
import { ChosenFilters, FilterPanel, FiltersButton, narrows, ownOf, useNarrowedSeries, useNarrowedVideos, type CategoryChoice } from './narrowing';
import { countsOf, titlesWith, useOrganise, type OrgTitle } from './organise';
import { OrganisedTile } from './OrganisedPage';
import { useOrganiseDialogs } from './OrganiseDialogs';
import { SelectionActions, useSelecting } from './Selecting';
import { usePeople } from './online';
import { useRemembered } from './remember';
import { NO_VIEW, restoreView, type ShelfView } from './browse';
import {
  CLIP_KINDS, SERIES_SORTS, STREAMING_SECTIONS, VIDEO_SORTS, buildShelf, categoriesIn, categoryName, clipKindsIn, hasRows, hiddenOf, inCategory, inVerticalGroup, searchEpisodes, searchStreaming, shelve,
  suggestStreaming, verticalGroups, withPeople, type AlsoBy, type Category, type StreamingSection, type VerticalGroup, type VideoSort,
} from './streaming';
import { ShelfRows, StreamingHome, type RowsOpen } from './StreamingHome';
import type { OpenTitle } from './TitleRows';
import { PageNav } from './PageNav';
import { useLatest } from './steady';
import { pageScroller, useTitles } from './useTitles';
import { usePlayVideo } from './playback';
import { seriesKey, useSaved, videoLiked, videoOffFeed } from './saved';
import { CastCard } from './TitleCredits';
import { EpisodeTile, SeriesGrid, VideoGrid } from './VideoPages';
import { ViewButton, type Layout } from './ViewButton';
import { WatchlistTile } from './WatchlistPages';
import { useWatchlists } from './watchlists';
import { useWatchlistDialogs } from './WatchlistActions';

type Shelf = 'movies' | 'series' | 'clips' | 'verticals';

const ICONS: Record<StreamingSection, ReactNode> = {
  home: <IconHome size={18} />,
  movies: <IconFilm size={18} />,
  series: <IconSeries size={18} />,
  clips: <IconFileVideo size={18} />,
  verticals: <IconVideoTall size={18} />,
  collections: <IconLayers size={18} />,
  watchlists: <IconListPlay size={18} />,
};
/** What the person made comes after a line, as icons alone. */
const SECTIONS: SegmentedOption<StreamingSection>[] = STREAMING_SECTIONS.map((value) => ({
  value,
  label: strings.streaming.views[value].label,
  icon: ICONS[value],
  iconOnly: value === 'collections' || value === 'watchlists',
  divided: value === 'collections',
}));
// The upright videos open with the latest first: they are a feed more than a catalogue.
const DEFAULT_SORTS: Record<Shelf, VideoSort> = { movies: 'az', series: 'az', clips: 'az', verticals: 'added' };
const SHELVES: Shelf[] = ['movies', 'series', 'clips', 'verticals'];
/** The shelves of clips: a grid of pictures, with the kinds of clip where the others have categories. */
const isClipShelf = (section: StreamingSection): section is 'clips' | 'verticals' => section === 'clips' || section === 'verticals';
const isShelf = (section: StreamingSection): section is Shelf => (SHELVES as StreamingSection[]).includes(section);
/** The shelves that open on rows, and can be a grid instead; clips and upright videos are always one. */
type RowShelf = 'movies' | 'series';
const DEFAULT_LAYOUTS: Record<RowShelf, Layout> = { movies: 'rows', series: 'rows' };
const isRowShelf = (section: StreamingSection): section is RowShelf => section === 'movies' || section === 'series';
const isLayouts = (v: unknown) => !!v && typeof v === 'object' && (['movies', 'series'] as const).every((k) => ['rows', 'grid'].includes((v as Record<string, string>)[k]));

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
/** A group of the upright videos by its name: one of its own, or a kind of clip. */
const groupName = (g: VerticalGroup) => (g === 'all' || g === 'liked' || g === 'new' || g === 'unseen' || g === 'hidden' ? strings.verticals.groups[g] : strings.clips.kinds[g]);
/** Back, from a title's page: where it was opened. */
const BACK: Record<StreamingSection, string> = {
  home: strings.videos.backHome,
  movies: strings.videos.allMovies,
  series: strings.videos.allSeries,
  clips: strings.videos.allClips,
  verticals: strings.videos.allVerticals,
  collections: strings.streaming.views.collections.label,
  watchlists: strings.streaming.views.watchlists.label,
};

/**
 * Streaming (D15): films, series, clips and upright videos. Its sections are Home (a banner and rows of suggestions),
 * the four shelves, and the person's own collections and watchlists. They stand in the window's top bar, in place of
 * the title (ux.md §6, 2026-12-20; in Big Picture, which has another bar, over the page's controls), and stay there
 * while a title's page is open: choosing one closes it. The page has one line of controls: Back and Forward, the
 * search in the middle, then on a shelf Filters and View. The filters are a column beside the titles, with the genres
 * (the kinds of clip, the upright videos' groups) first among them; closed, what is chosen stays over the titles.
 * How a shelf was narrowed is kept between visits, like its sort. Movies and Series open on rows (Plan 10's Round Y):
 * the grid is in View, and shows by itself while a genre, a filter, Saved or a search narrows the shelf, or a row's
 * "See all" led to it. The search looks through all four shelves: on Home it lists what it finds of each (and the
 * episodes it finds by their own name), on a shelf it narrows that shelf. The upright videos (Plan 11's Round AA) have
 * a filter by folder, and Play all and Shuffle for what is shown. Adding to the library is not here: an empty
 * library's page and Settings → Library have it, and what wants a look is in the notification center.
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
  const playVideo = usePlayVideo();
  const [keptSorts, setSorts] = useRemembered<Partial<Record<Shelf, VideoSort>>>('pastelmedia_streaming_sort', DEFAULT_SORTS, (v) => !!v && typeof v === 'object');
  // What an older version kept has no order for a shelf that came later.
  const sorts = useMemo<Record<Shelf, VideoSort>>(() => ({ ...DEFAULT_SORTS, ...keptSorts }), [keptSorts]);
  const [layouts, setLayouts] = useRemembered<Record<RowShelf, Layout>>('pastelmedia_streaming_layout', DEFAULT_LAYOUTS, isLayouts);
  /** The shelf whose grid a row's "See all" asked for: until its rows are asked for again, whatever is kept. */
  const [seeing, setSeeing] = useState<RowShelf | null>(null);
  const [hero, setHero] = useState(0);
  const history = useHistory(library != null);
  const shelves = useMemo(() => shelve(library ?? EMPTY_LIBRARY, history), [library, history]);
  const selectingStop = useRef<() => void>(() => {});
  const viewsNow = useRef(views);
  viewsNow.current = views;
  // A title's section (and a clip's kind) are links under its name: that shelf, and narrowed by nothing else. Back
  // from the shelf undoes it: the section that was open, and the shelf as it was.
  const sortsNow = useRef(sorts);
  sortsNow.current = sorts;
  const toShelf = useLatest((shelf: Shelf, to: string) => {
    const [was, wasView] = [section, views.shelves[shelf]];
    selectingStop.current();
    setQuery('');
    setKept({ shelves: { ...views.shelves, [shelf]: { ...NO_VIEW, category: to } } });
    setSeeing(null);
    setSection(shelf);
    return () => {
      setKept({ shelves: { ...viewsNow.current.shelves, [shelf]: wasView } });
      setSection(was);
    };
  });
  // A shelf that turns from rows into its grid, or back, starts at its top. Before the pages' own effect, which puts
  // back how far a place was scrolled when Back returns to it.
  const shape = useRef<{ section: StreamingSection; layout: Layout }>({ section, layout: 'grid' });
  const shaped = useRef(shape.current);
  useLayoutEffect(() => {
    const [was, now] = [shaped.current, shape.current];
    shaped.current = now;
    const main = was.section === now.section && was.layout !== now.layout ? pageScroller() : null;
    if (main) main.scrollTop = 0;
  });
  // A title's page closes with the focus back on the tile that opened it, so a keyboard user keeps their place.
  const stack = useTitles({ library, shelves, history, backLabel: BACK[section], toShelf });
  // Each section keeps its place while the app runs (ux.md §6, 2026-12-10): how far it was scrolled is noted when
  // another is chosen and put back on return; choosing the section that is open goes to its top.
  const places = useRef<Partial<Record<StreamingSection, number>>>({});
  const place = useRef<number | null>(null);
  const choose = (to: StreamingSection) => {
    // From a title's page: it closes, and the section it was opened from is as far as it was then.
    const under = stack.closeAll();
    places.current[section] = under ?? pageScroller()?.scrollTop ?? 0;
    place.current = to !== section ? (places.current[to] ?? 0) : under === undefined ? null : 0;
    if (to === section) {
      const main = pageScroller();
      if (main && under === undefined) main.scrollTop = 0;
      // A shelf starts with its rows.
      if (seeing === to || under !== undefined) {
        setSeeing(null);
        stack.forget();
      }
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
  }, [section, stack.depth]);
  const { openPerson } = stack;
  // Titles are found by their people too: by a director, or someone of the cast; and by the person's own labels and collections.
  const people = usePeople(query);
  const org = useOrganise();
  const also = useMemo<AlsoBy | undefined>(() => {
    if (org.tags.length + org.members.length === 0) return undefined;
    const words = (own: { label: string[]; collection: string[] }) => [...own.label, ...own.collection].join(' ');
    return { video: (v) => words(ownOf(org, { video: v })), series: (s) => words(ownOf(org, { series: s })) };
  }, [org]);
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
  // The upright videos have their groups there: one that has nothing left shows them all again.
  const liked = useMemo(() => (v: LibVideo) => videoLiked(saved, v), [saved]);
  // One taken out of the feed is only in the group of the hidden ones.
  const offFeed = useMemo(() => (v: LibVideo) => videoOffFeed(saved, v), [saved]);
  const groups = useMemo(() => verticalGroups(shelves.verticals, history, liked, undefined, offFeed), [shelves, history, liked, offFeed]);
  const group: VerticalGroup = section === 'verticals' ? groups.find((g) => g === view.category) ?? 'all' : 'all';
  const notify = useNotify();
  // What the open shelf has before Saved and its filters: found, of the category (or the kind of clip).
  const ofShelf = useMemo(
    () => ({
      films: inCategory(found.films, section === 'movies' ? category : 'all'),
      clips: kind === 'all' ? found.clips : found.clips.filter((c) => c.clipKind === kind),
      verticals: inVerticalGroup(found.verticals, group, history, liked, undefined, offFeed),
      series: inCategory(found.series, section === 'series' ? category : 'all'),
    }),
    [found, section, category, kind, group, history, liked, offFeed],
  );
  // Each kind in its grid's order; the shelf that is open is also narrowed by what was saved and its filters.
  const ofFilms = useNarrowedVideos(ofShelf.films, section === 'movies' ? view : null, sort, history);
  const ofClips = useNarrowedVideos(ofShelf.clips, section === 'clips' ? view : null, sort, history);
  const ofVerticals = useNarrowedVideos(ofShelf.verticals, section === 'verticals' ? view : null, sort, history, true);
  const ofSeries = useNarrowedSeries(ofShelf.series, section === 'series' ? view : null, sort, history);
  const [films, clips, verticals, series] = [ofFilms.titles, ofClips.titles, ofVerticals.titles, ofSeries.titles];
  const narrowed = section === 'series' ? ofSeries : section === 'clips' ? ofClips : section === 'verticals' ? ofVerticals : ofFilms;

  // Several titles of the open shelf can be ticked, to act on them together.
  const shown = useMemo<OrgTitle[]>(
    () => (section === 'movies' ? films.map((video) => ({ video })) : section === 'clips' ? clips.map((video) => ({ video })) : section === 'verticals' ? verticals.map((video) => ({ video })) : section === 'series' ? series.map((s) => ({ series: s })) : []),
    [section, films, clips, verticals, series],
  );
  const selecting = useSelecting(shown);
  selectingStop.current = selecting.stop;

  // The rows Movies and Series open on. The grid shows while anything narrows the shelf, several titles are being
  // ticked, or a "See all" asked for it; and for a library that has no row to show.
  const shelfHome = useMemo(() => (isRowShelf(section) ? buildShelf(shelves, section, history, hiddenOf(saved)) : null), [section, shelves, history, saved]);
  const rows = shelfHome && hasRows(shelfHome) ? shelfHome : null;
  const asGrid = query.trim() !== '' || category !== 'all' || narrows(view, narrowed.chosen) || selecting.on;
  const layout: Layout = !rows || !isRowShelf(section) || asGrid || seeing === section ? 'grid' : layouts[section];
  shape.current = { section, layout };
  const setLayout = (shelf: RowShelf, to: Layout) => {
    setLayouts({ ...layouts, [shelf]: to });
    if (to === 'grid') return;
    // The rows are of the whole shelf: what narrowed it is taken off.
    selecting.stop();
    setSeeing(null);
    setQuery('');
    setView(shelf, NO_VIEW);
    stack.forget();
  };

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
  const watchlists = useWatchlists();
  const watchlistDialogs = useWatchlistDialogs();
  const organise = useOrganiseDialogs();

  const partsInTopBar = usePartsInTopBar();
  const [filtersOpen, setFiltersOpen] = useState(false);
  const filtersButton = useRef<HTMLButtonElement>(null);

  const sections = (
    <SegmentedControl
      options={SECTIONS}
      track={!partsInTopBar}
      size={partsInTopBar ? 'lg' : 'md'}
      value={section}
      onChange={(to) => {
        // A selection is of one shelf.
        selecting.stop();
        choose(to);
      }}
      ariaLabel={strings.streaming.viewsLabel}
    />
  );
  const withSections = (page: ReactNode) => (
    <>
      {partsInTopBar ? <InTopBar>{sections}</InTopBar> : undefined}
      {page}
    </>
  );

  if (!library) return withSections(<Reading size="page">{strings.library.reading}</Reading>);

  if (stack.view) return withSections(stack.view);

  const searching = query.trim() !== '';
  const nothing = <Nothing size="page" icon={<IconSearch />} title={strings.streaming.nothingFound(query.trim())} />;
  const openVideo = (v: { id: string }) => open({ kind: 'video', id: v.id }, v.id);
  const openSeries = (s: { id: string }) => open({ kind: 'series', id: s.id }, s.id);
  const filmsGrid = <VideoGrid videos={films} history={history} label={strings.streaming.views.movies.label} onOpen={openVideo} selecting={selecting} />;
  const seriesGrid = <SeriesGrid series={series} history={history} label={strings.streaming.views.series.label} onOpen={openSeries} selecting={selecting} />;
  const clipsGrid = <VideoGrid videos={clips} history={history} label={strings.streaming.views.clips.label} onOpen={openVideo} selecting={selecting} shape="wide" />;
  // An upright video opens in the feed, with the ones shown around it a wheel's turn away: in their order, or
  // shuffled. Its own page is in its menu. One whose file can't be found opens its page, which offers to find it.
  const feed = verticals.filter((v) => !v.missing);
  const feedName = group === 'all' ? strings.streaming.views.verticals.label : strings.feed.of(strings.streaming.views.verticals.label, groupName(group));
  const playFeed = (list: LibVideo[], first: LibVideo | undefined = list[0]) => {
    if (first) playVideo(first, { source: { list, feed: { name: feedName } }, fromStart: true });
  };
  const verticalsGrid = (
    <VideoGrid
      videos={verticals}
      history={history}
      label={strings.streaming.views.verticals.label}
      onOpen={(v) => (v.missing ? openVideo(v) : playFeed(feed, v))}
      onPage={openVideo}
      selecting={selecting}
      shape="tall"
    />
  );
  // What the rows of Home and of a shelf open. "See all" of a category is its page; of an order, or of what was saved,
  // that shelf's grid, and Back there returns to the rows as they were.
  const rowsOpen: RowsOpen = {
    onOpen: open,
    onSaga: stack.openSaga,
    onCollection: stack.openCollection,
    onSeeAll: (to, how, from) => {
      if (how.category) return stack.openCategory(to, how.category, from);
      stack.leave(
        () => {
          const was = { view: viewsNow.current.shelves[to], sort: sortsNow.current[to], section, seeing };
          setKept({ shelves: { ...viewsNow.current.shelves, [to]: { ...NO_VIEW, saved: !!how.saved } } });
          if (how.sort) setSorts({ ...sortsNow.current, [to]: how.sort });
          setSeeing(to);
          setSection(to);
          return () => {
            setKept({ shelves: { ...viewsNow.current.shelves, [to]: was.view } });
            setSorts({ ...sortsNow.current, [to]: was.sort });
            setSeeing(was.seeing);
            setSection(was.section);
          };
        },
        strings.streaming.views[section].label,
        from,
      );
    },
  };
  // The kind of the clips that are ticked: said for them all at once.
  const kindMenu =
    isClipShelf(section) && selecting.titles.length > 0 ? (
      <Menu
        align="end"
        ariaLabel={strings.clips.setKind}
        triggerClassName="mp-bar-menu"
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
        {...rowsOpen}
      />
    );
  } else if (section === 'home') {
    // A search on Home lists what it finds on each shelf.
    const parts = [
      { key: 'film', count: films.length, grid: filmsGrid },
      { key: 'series', count: series.length, grid: seriesGrid },
      { key: 'clip', count: clips.length, grid: clipsGrid },
      { key: 'vertical', count: verticals.length, grid: verticalsGrid },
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
    // Films and series, then the episodes found by their own name, then clips and upright videos.
    const isClips = (p: (typeof parts)[number]) => p.key === 'clip' || p.key === 'vertical';
    const [filmsAndSeries, clipsOnly] = [parts.filter((p) => p.count > 0 && !isClips(p)), parts.filter((p) => p.count > 0 && isClips(p))];
    content = parts.some((p) => p.count > 0) || episodes.length > 0 ? [faces, ...filmsAndSeries.map(block), named, ...clipsOnly.map(block)] : nothing;
  } else if (isShelf(section)) {
    const [all, count, grid] =
      section === 'movies' ? [shelves.films.length, films.length, filmsGrid] : section === 'series' ? [shelves.series.length, series.length, seriesGrid] : section === 'verticals' ? [shelves.verticals.length, verticals.length, verticalsGrid] : [shelves.clips.length, clips.length, clipsGrid];
    content = all === 0 ? <Nothing size="page" icon={section === 'series' ? <IconMonitor /> : <IconFileVideo />} title={strings.empty[section]}>{strings.streaming.views[section].empty}</Nothing> : layout === 'rows' && rows && isRowShelf(section) ? <ShelfRows shelf={section} home={rows} shelves={shelves} history={history} {...rowsOpen} /> : count === 0 ? nothing : grid;
  }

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

  const search = (
    <Combobox
      variant="search"
      className="mp-search"
      value={query}
      onChange={setQuery}
      suggestions={section === 'collections' || section === 'watchlists' ? [] : suggestions}
      onPick={pick}
      placeholder={section === 'collections' ? strings.streaming.searchCollections : section === 'watchlists' ? strings.streaming.searchWatchlists : strings.streaming.search}
    />
  );
  // New collection or New watchlist, once there is one (before that the empty grid offers it).
  const make =
    section === 'collections' && org.collections.length > 0 ? (
      <Button icon={<IconPlus />} onClick={organise.newCollection}>
        {strings.organise.newCollection}
      </Button>
    ) : section === 'watchlists' && watchlists.length > 0 ? (
      <Button icon={<IconPlus />} onClick={() => watchlistDialogs.create()}>
        {strings.watchlists.new}
      </Button>
    ) : undefined;
  // Back and Forward, the search in the middle of the line, then what acts on the titles shown (ux.md §6, 2026-12-20).
  const toolbar = (end?: ReactNode) => (
    <div className="mp-toolbar-lines">
      {partsInTopBar ? undefined : sections}
      <div className="mp-toolbar-line mp-toolbar-line--centred">
        {/* Back is live after a link led here from a title's page; Forward after a Back (ux.md §6, 2026-12-10). */}
        <PageNav bare backLabel={stack.rootBack?.name} onBack={stack.rootBack?.run} onForward={stack.forward} />
        <div className="mp-toolbar-search">{search}</div>
        {end ? (
          <Toolbar label={strings.streaming.controls} className="mp-toolbar-end">
            {end}
          </Toolbar>
        ) : undefined}
      </div>
    </div>
  );

  // Home is a showcase (ux.md §6, the restyle): under its line, its banner and rows are the page.
  if (section === 'home') {
    return withSections(
      <div className="mp-parts">
        {toolbar()}
        {content}
      </div>,
    );
  }
  if (!isShelf(section)) {
    return withSections(
      <BrowseLayout bare label={strings.streaming.views[section].label} toolbar={toolbar(make)}>
        {content}
      </BrowseLayout>,
    );
  }

  // A shelf's first filter: a genre, a kind of clip, or a group of the upright videos.
  const choice: CategoryChoice =
    section === 'clips'
      ? { label: strings.clips.kindsLabel, all: strings.clips.all, value: kind, options: kinds.map((k) => ({ value: k, label: strings.clips.kinds[k] })) }
      : section === 'verticals'
        ? { label: strings.verticals.groupsLabel, all: strings.verticals.groups.all, value: group, options: groups.filter((g) => g !== 'all').map((g) => ({ value: g, label: groupName(g) })) }
        : { label: strings.streaming.categoriesLabel, all: strings.streaming.allCategories, value: category, options: tabs.map((c) => ({ value: c, label: categoryName(c), count: inCategory<LibVideo | LibSeries>(section === 'movies' ? found.films : found.series, c).length })) };
  const filters = { of: narrowed, view, category: choice, onView: (change: Partial<ShelfView>) => setView(section, change) };
  const whole = section === 'movies' ? shelves.films.length : shelves[section].length;
  // Over a grid: how many titles it has, the filters in use while their column is closed, and the feed's two buttons.
  const headline =
    whole > 0 && layout === 'grid' ? (
      <div className="mp-found mp-found--over">
        <p className="mp-found-count">{strings.streaming.counts[section](shown.length)}</p>
        {filtersOpen ? undefined : <ChosenFilters {...filters} />}
        {section === 'verticals' && feed.length > 0 && !selecting.on ? (
          <div className="mp-toolbar-end">
            <Button size="sm" icon={<IconPlay />} onClick={() => playFeed(feed)}>
              {strings.verticals.playAll}
            </Button>
            <Button size="sm" icon={<IconShuffle />} onClick={() => playFeed(shuffled(feed))}>
              {strings.verticals.shuffle}
            </Button>
          </div>
        ) : undefined}
      </div>
    ) : undefined;
  return withSections(
    <>
      <BrowseLayout
        bare
        label={strings.streaming.views[section].label}
        toolbar={toolbar(
          whole > 0 ? (
            <>
              <FiltersButton ref={filtersButton} {...filters} open={filtersOpen} onOpen={setFiltersOpen} />
              <ViewButton
                layout={rows && isRowShelf(section) ? { value: layout, onChange: (to) => setLayout(section, to) } : undefined}
                sort={layout === 'grid' ? { orders, labels: strings.streaming.sorts, value: sort, onChange: (order) => setSorts({ ...sorts, [section]: order }) } : undefined}
                selecting={shown.length > 0 ? selecting : undefined}
              />
            </>
          ) : undefined,
        )}
        asideLabel={strings.browse.title}
        aside={
          filtersOpen && whole > 0 ? (
            <FilterPanel
              {...filters}
              onClose={() => {
                setFiltersOpen(false);
                filtersButton.current?.focus();
              }}
            />
          ) : undefined
        }
      >
        {headline}
        {content}
      </BrowseLayout>
      <SelectionActions selecting={selecting} more={kindMenu} />
    </>,
  );
}
