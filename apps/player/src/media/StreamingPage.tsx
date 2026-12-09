import { useEffect, useMemo, useState } from 'react';
import {
  BrowseLayout, Combobox, EmptyState, FilterChips, FilterMenu, FilterToggle, IconButton, IconChevronDown, IconFileVideo, IconLayers, IconMonitor, IconTag, IconUser, IconWarning, MediaRow, Menu,
  SegmentedControl, TextButton, Toolbar, ToolbarGroup, type ComboboxOption,
} from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { setClipKind } from './corrections';
import { useHistory } from './history';
import { AddButtons } from './LibraryFolders';
import { EMPTY_LIBRARY, usePosters, type LibSeries, type LibVideo, type Library } from './library';
import { matcher } from './listing';
import { collectionsOf, countsOf, labelsOf, useOrganise, type OrgTitle } from './organise';
import { SelectButton, SelectionActions, useSelecting } from './Selecting';
import { LookDialog } from './LookDialog';
import { refreshOnline, useOnline, usePeople } from './online';
import { useRemembered } from './remember';
import { SortMenu } from './SortMenu';
import { TileSizeSlider } from './TileSizeSlider';
import { FILTER_KEYS, NO_FILTERS, NO_VIEW, anyFilter, filterOptions, narrow, offered, restoreView, type FilterKey, type ShelfView } from './browse';
import {
  CLIP_KINDS, SERIES_SORTS, STREAMING_SECTIONS, VIDEO_SORTS, WATCH_FILTERS, categoriesIn, clipKindsIn, inCategory, keep, searchEpisodes, searchStreaming, seriesState, shelve, sortSeries,
  sortVideos, suggestStreaming, videoState, withPeople, type AlsoBy, type Category, type StreamingSection, type VideoSort, type Watch,
} from './streaming';
import { StreamingHome, type OpenTitle } from './StreamingHome';
import { useTitles } from './useTitles';
import { filmSaved, isSaved, seriesKey, useSaved } from './saved';
import { CastCard, EpisodeTile, SeriesGrid, VideoGrid } from './VideoPages';

type Shelf = Exclude<StreamingSection, 'home'>;

const SECTIONS = STREAMING_SECTIONS.map((value) => ({ value, label: strings.streaming.views[value].label }));
const WATCH_OPTIONS = WATCH_FILTERS.map((value) => ({ value, label: strings.streaming.watch[value] }));
const DEFAULT_SORTS: Record<Shelf, VideoSort> = { movies: 'az', series: 'az', clips: 'az' };
const SHELVES: Shelf[] = ['movies', 'series', 'clips'];

/** How the shelves were last narrowed, kept on this device: what was watched (one choice for all three), and each shelf's own view. */
interface Views {
  watch: Watch;
  shelves: Record<Shelf, ShelfView>;
}

/** What was kept, read by this version (browse.ts `restoreView`). */
function restoreViews(value: unknown): Views {
  const kept = (value && typeof value === 'object' ? value : {}) as { watch?: unknown; shelves?: Record<string, unknown> };
  const shelves = kept.shelves && typeof kept.shelves === 'object' ? kept.shelves : {};
  return {
    watch: WATCH_FILTERS.find((w) => w === kept.watch) ?? 'all',
    shelves: Object.fromEntries(SHELVES.map((shelf) => [shelf, restoreView(shelves[shelf])])) as Record<Shelf, ShelfView>,
  };
}
/** Back, from a title's page: where it was opened. */
const BACK: Record<StreamingSection, string> = {
  home: strings.videos.backHome,
  movies: strings.videos.allMovies,
  series: strings.videos.allSeries,
  clips: strings.videos.allClips,
};

/** Titles that want a person's look, when there are any: an icon beside what acts on the library. */
function LookButton() {
  const online = useOnline();
  const [open, setOpen] = useState(false);
  const n = online?.tmdbKey ? online.look : 0;
  return (
    <>
      {n > 0 ? (
        <IconButton label={strings.look.open(n)} surface={0} onClick={() => setOpen(true)}>
          <IconWarning size={18} />
        </IconButton>
      ) : undefined}
      <LookDialog
        open={open}
        onClose={() => {
          setOpen(false);
          void refreshOnline();
        }}
      />
    </>
  );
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
  const { watch } = views;
  const setWatch = (to: Watch) => setKept({ ...views, watch: to });
  /** Changes how one shelf is narrowed. */
  const setView = (shelf: Shelf, change: Partial<ShelfView>) => setKept({ ...views, shelves: { ...views.shelves, [shelf]: { ...views.shelves[shelf], ...change } } });
  const view = section === 'home' ? NO_VIEW : views.shelves[section];
  const saved = useSaved();
  const [sorts, setSorts] = useRemembered<Record<Shelf, VideoSort>>('pastelmedia_streaming_sort', DEFAULT_SORTS, (v) => !!v && typeof v === 'object');
  const [hero, setHero] = useState(0);
  const history = useHistory(library != null);
  // What wants a look changes with the library.
  useEffect(() => {
    if (library) void refreshOnline();
  }, [library]);
  const shelves = useMemo(() => shelve(library ?? EMPTY_LIBRARY, history), [library, history]);
  // A title's page closes with the focus back on the tile that opened it, so a keyboard user keeps their place.
  const stack = useTitles({ library, shelves, history, backLabel: BACK[section] });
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
  const sort = section !== 'home' && orders.includes(sorts[section]) ? sorts[section] : 'az';
  // The categories of the shelf that is open. One whose last title is gone shows everything again.
  const tabs = useMemo(() => (section === 'movies' ? categoriesIn(shelves.films) : section === 'series' ? categoriesIn(shelves.series) : []), [section, shelves]);
  const asked = (section === 'movies' || section === 'series' ? view.category : 'all') as Category;
  const category = tabs.includes(asked) ? asked : 'all';
  // Clips have their kinds where films have their categories: only the kinds some clip is of.
  const kinds = useMemo(() => clipKindsIn(shelves.clips), [shelves]);
  const kind = section === 'clips' ? kinds.find((k) => k === view.category) ?? 'all' : 'all';
  const notify = useNotify();
  // What the open shelf has before Saved and its filters: found, of the category, in the watch state asked for.
  const watched = useMemo(
    () => ({
      films: keep(inCategory(found.films, section === 'movies' ? category : 'all'), watch, (v) => videoState(v, history)),
      clips: keep(kind === 'all' ? found.clips : found.clips.filter((c) => c.clipKind === kind), watch, (v) => videoState(v, history)),
      series: keep(inCategory(found.series, section === 'series' ? category : 'all'), watch, (s) => seriesState(s, history)),
    }),
    [found, section, category, kind, watch, history],
  );
  // Only what was saved, on the shelf that asks for it; how many that is says whether the chip is worth showing.
  const savedOf = useMemo(
    () => ({
      films: watched.films.filter((v) => filmSaved(saved, v)),
      clips: watched.clips.filter((v) => filmSaved(saved, v)),
      series: watched.series.filter((s) => isSaved(saved, 'series', seriesKey(s))),
    }),
    [watched, saved],
  );
  const savedCount = section === 'movies' ? savedOf.films.length : section === 'series' ? savedOf.series.length : section === 'clips' ? savedOf.clips.length : 0;
  const listed = useMemo(
    () => ({
      films: section === 'movies' && view.saved ? savedOf.films : watched.films,
      clips: section === 'clips' && view.saved ? savedOf.clips : watched.clips,
      series: section === 'series' && view.saved ? savedOf.series : watched.series,
    }),
    [watched, savedOf, section, view.saved],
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

  if (!library) return <EmptyState>{strings.library.reading}</EmptyState>;

  if (stack.view) return <>{stack.view}</>;

  const searching = query.trim() !== '';
  const nothing = <EmptyState>{strings.streaming.nothingFound(query.trim())}</EmptyState>;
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
    content = <EmptyState>{strings.streaming.views.home.empty}</EmptyState>;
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
          setKept({ watch: 'all', shelves: { ...views.shelves, [to]: { ...NO_VIEW, category: how.category ?? 'all' } } });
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
  } else {
    const [all, count, grid] =
      section === 'movies' ? [shelves.films.length, films.length, filmsGrid] : section === 'series' ? [shelves.series.length, series.length, seriesGrid] : [shelves.clips.length, clips.length, clipsGrid];
    content = all === 0 ? <EmptyState>{strings.streaming.views[section].empty}</EmptyState> : count === 0 ? nothing : grid;
  }

  const sections = (
    <SegmentedControl
      options={SECTIONS}
      value={section}
      onChange={(to) => {
        // A selection is of one shelf.
        selecting.stop();
        setSection(to);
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
      suggestions={suggestions}
      onPick={pick}
      placeholder={strings.streaming.search}
    />
  );

  // Home is a showcase (ux.md §6, the restyle): its banner and rows are the page, under the controls as before.
  if (section === 'home') {
    return (
      <div className="mp-streaming">
        <div className="mp-page-controls">
          <div className="mp-page-head">{sections}</div>
          <div className="mp-page-head">
            {search}
            <LookButton />
            <AddButtons preset="movies" icons />
          </div>
        </div>
        {content}
      </div>
    );
  }

  // A shelf: the sections and its categories, then every other control, in the toolbar card; the tiles in the content card.
  const categories =
    (section === 'movies' || section === 'series') && tabs.length > 0 ? (
      <FilterChips
        variant="tabs"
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
        variant="tabs"
        options={[{ value: 'all', label: strings.clips.all }, ...kinds.map((k) => ({ value: k as string, label: strings.clips.kinds[k] }))]}
        value={kind}
        onChange={(k: string) => setView('clips', { category: k })}
        ariaLabel={strings.clips.kindsLabel}
      />
    ) : undefined;
  return (
    <>
      <BrowseLayout
        label={strings.streaming.views[section].label}
        toolbar={
          <div className="mp-toolbar-lines">
            <div className="mp-toolbar-line">
              {sections}
              <div className="mp-toolbar-end">
                {search}
                {shown.length > 0 ? <SelectButton selecting={selecting} /> : undefined}
                <LookButton />
                <AddButtons preset="movies" icons />
              </div>
            </div>
            {categories}
            <Toolbar label={strings.streaming.controls} className="mp-toolbar">
              <FilterChips options={WATCH_OPTIONS} value={watch} onChange={setWatch} ariaLabel={strings.streaming.watchLabel} />
              {savedCount > 0 || view.saved ? (
                <FilterToggle label={strings.browse.saved} count={savedCount} pressed={view.saved} onChange={(on) => setView(section, { saved: on })} />
              ) : undefined}
              {FILTER_KEYS.filter((key) => choices[key].length > 0).map((key: FilterKey) => (
                <FilterMenu
                  key={key}
                  label={strings.browse.filters[key]}
                  options={choices[key]}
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
                <SortMenu orders={orders} labels={strings.streaming.sorts} value={sort} onChange={(order) => setSorts({ ...sorts, [section]: order })} />
              </ToolbarGroup>
            </Toolbar>
          </div>
        }
      >
        {content}
      </BrowseLayout>
      <SelectionActions selecting={selecting} more={kindMenu} />
    </>
  );
}
