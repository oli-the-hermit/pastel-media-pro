import { useEffect, useMemo, useRef, useState } from 'react';
import { Combobox, EmptyState, FilterChips, IconButton, IconFileVideo, IconMonitor, IconUser, IconWarning, MediaRow, SegmentedControl, type ComboboxOption } from '@pastel-studio/react';
import { strings } from '../strings';
import { useHistory } from './history';
import { AddButtons } from './LibraryFolders';
import { EMPTY_LIBRARY, usePosters, type LibVideo, type Library } from './library';
import { LookDialog } from './LookDialog';
import { refreshOnline, useOnline, usePeople } from './online';
import { PersonPage, type PersonRef } from './PersonPage';
import { useRemembered } from './remember';
import { SortMenu } from './SortMenu';
import {
  SERIES_SORTS, STREAMING_SECTIONS, VIDEO_SORTS, WATCH_FILTERS, categoriesIn, inCategory, keep, searchStreaming, seriesState, shelve, sortSeries, sortVideos,
  suggestStreaming, videoState, withPeople, type Category, type StreamingSection, type VideoSort, type Watch,
} from './streaming';
import { StreamingHome, type OpenTitle } from './StreamingHome';
import { CastCard, SeriesGrid, SeriesTitle, VideoGrid, VideoTitle } from './VideoPages';

type Shelf = Exclude<StreamingSection, 'home'>;

const SECTIONS = STREAMING_SECTIONS.map((value) => ({ value, label: strings.streaming.views[value].label }));
const WATCH_OPTIONS = WATCH_FILTERS.map((value) => ({ value, label: strings.streaming.watch[value] }));
const DEFAULT_SORTS: Record<Shelf, VideoSort> = { movies: 'az', series: 'az', clips: 'az' };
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

/** A title open on its own page, over the lists. */
type Opened = { kind: 'video' | 'series'; id: string };
/** Someone's page, over what it was opened from (a title, or a search). */
type OpenedPerson = { person: PersonRef };

/**
 * Streaming (D15): films, series and clips. Its sections are Home (a banner and rows of suggestions) and the three
 * shelves. Controls as on every media page (ux.md §6): the sections, a segmented control, above; the search, a
 * field across the page, with Add a folder / Add files as bare icons at its end; and on a shelf, what was watched
 * as chips with the sort, a quiet menu, at the end. Movies and Series have their categories as tabs under the sections. The search looks through all three shelves: on Home it lists
 * what it finds of each, on a shelf it narrows that shelf.
 */
export function StreamingPage({ library }: { library: Library | null }) {
  const [section, setSection] = useState<StreamingSection>('home');
  const [query, setQuery] = useState('');
  const [watch, setWatch] = useState<Watch>('all');
  const [picked, setPicked] = useState<{ movies: Category; series: Category }>({ movies: 'all', series: 'all' });
  const [sorts, setSorts] = useRemembered<Record<Shelf, VideoSort>>('pastelmedia_streaming_sort', DEFAULT_SORTS, (v) => !!v && typeof v === 'object');
  const [opened, setOpened] = useState<Opened | null>(null);
  const [person, setPerson] = useState<OpenedPerson | null>(null);
  const [hero, setHero] = useState(0);
  const history = useHistory(library != null);
  // What wants a look changes with the library.
  useEffect(() => {
    if (library) void refreshOnline();
  }, [library]);
  const shelves = useMemo(() => shelve(library ?? EMPTY_LIBRARY, history), [library, history]);
  // Titles are found by their people too: by a director, or someone of the cast.
  const people = usePeople(query);
  const found = useMemo(() => withPeople(searchStreaming(shelves, query), shelves, people), [shelves, query, people]);

  const orders = section === 'series' ? SERIES_SORTS : VIDEO_SORTS;
  const sort = section !== 'home' && orders.includes(sorts[section]) ? sorts[section] : 'az';
  // The categories of the shelf that is open. One whose last title is gone shows everything again.
  const tabs = useMemo(() => (section === 'movies' ? categoriesIn(shelves.films) : section === 'series' ? categoriesIn(shelves.series) : []), [section, shelves]);
  const asked = section === 'movies' || section === 'series' ? picked[section] : 'all';
  const category = tabs.includes(asked) ? asked : 'all';
  const films = useMemo(
    () => sortVideos(keep(inCategory(found.films, section === 'movies' ? category : 'all'), watch, (v) => videoState(v, history)), sort, history),
    [found, section, category, watch, sort, history],
  );
  const clips = useMemo(() => sortVideos(keep(found.clips, watch, (v) => videoState(v, history)), sort, history), [found, watch, sort, history]);
  const series = useMemo(
    () => sortSeries(keep(inCategory(found.series, section === 'series' ? category : 'all'), watch, (s) => seriesState(s, history)), sort, history),
    [found, section, category, watch, sort, history],
  );

  const titles = useMemo(() => suggestStreaming(shelves, query), [shelves, query]);
  const art = usePosters(
    useMemo(() => [...titles.map((t) => t.picture), ...people.slice(0, 4).map((p) => p.face)], [titles, people]),
    'tile',
  );
  const suggestions = useMemo<ComboboxOption[]>(
    () => [
      ...titles.map((s, i) => ({
        id: `${s.kind}:${s.id}`,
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
    ],
    [titles, people, art],
  );

  // Closing a title's page puts the focus back on the tile that opened it, so a keyboard user keeps their place.
  const root = useRef<HTMLDivElement>(null);
  const returnTo = useRef<string | null>(null);
  // A series is kept by its key: its id is its place in the list, which changes with the library.
  const keyOf = (id: string) => shelves.series.find((s) => s.id === id)?.key ?? id;
  const open: OpenTitle = (title, tileId) => {
    returnTo.current = tileId;
    setOpened(title.kind === 'series' ? { kind: 'series', id: keyOf(title.id) } : title);
  };
  useEffect(() => {
    if (opened !== null || returnTo.current === null) return;
    const id = returnTo.current;
    returnTo.current = null;
    root.current?.querySelector<HTMLElement>(`[data-tile-id="${CSS.escape(id)}"]`)?.focus();
  }, [opened]);

  const pick = (option: ComboboxOption) => {
    const at = option.id.indexOf(':');
    setQuery('');
    const id = option.id.slice(at + 1);
    const someone = option.id.startsWith('person:') ? people.find((p) => String(p.id) === id) : undefined;
    if (someone) {
      setPerson({ person: someone });
      return;
    }
    setOpened(option.id.slice(0, at) === 'series' ? { kind: 'series', id: keyOf(id) } : { kind: 'video', id });
  };

  if (!library) return <EmptyState>{strings.library.reading}</EmptyState>;

  const close = () => setOpened(null);
  const openPerson = (p: PersonRef) => setPerson({ person: { id: p.id, name: p.name, face: p.face } });
  if (person) {
    const go = (to: Opened) => {
      setPerson(null);
      setOpened(to);
    };
    return (
      <PersonPage
        key={person.person.id}
        person={person.person}
        films={shelves.films}
        series={shelves.series}
        history={history}
        onOpenFilm={(v) => go({ kind: 'video', id: v.id })}
        onOpenSeries={(s) => go({ kind: 'series', id: s.key ?? s.id })}
        onBack={() => setPerson(null)}
        backLabel={strings.videos.backTitle}
      />
    );
  }
  if (opened?.kind === 'video') {
    // The same film, even when another of its files is the best one now.
    const is = (v: LibVideo) => v.id === opened.id || !!v.versions?.some((x) => x.id === opened.id);
    const video = shelves.films.find(is) ?? shelves.clips.find(is);
    // Marked as an episode: its series is what is open now, once the library has it.
    const marked = (seriesKey: string | null) => seriesKey && setOpened({ kind: 'series', id: seriesKey });
    if (video) return <VideoTitle key={opened.id} video={video} films={shelves.films} onOpen={(v) => setOpened({ kind: 'video', id: v.id })} onPerson={openPerson} backLabel={BACK[section]} onBack={close} onMarked={marked} />;
  }
  if (opened?.kind === 'series') {
    const show = library.series.find((s) => (s.key ?? s.id) === opened.id);
    if (show) return <SeriesTitle key={opened.id} series={show} backLabel={BACK[section]} onBack={close} onPerson={openPerson} />;
  }

  const searching = query.trim() !== '';
  const nothing = <EmptyState>{strings.streaming.nothingFound(query.trim())}</EmptyState>;
  const openVideo = (v: { id: string }) => open({ kind: 'video', id: v.id }, v.id);
  const openSeries = (s: { id: string }) => open({ kind: 'series', id: s.id }, s.id);
  const filmsGrid = <VideoGrid videos={films} history={history} label={strings.streaming.views.movies.label} onOpen={openVideo} />;
  const seriesGrid = <SeriesGrid series={series} history={history} label={strings.streaming.views.series.label} onOpen={openSeries} />;
  const clipsGrid = <VideoGrid videos={clips} history={history} label={strings.streaming.views.clips.label} onOpen={openVideo} />;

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
        onSeeAll={(to, order) => {
          setWatch('all');
          setPicked({ movies: 'all', series: 'all' });
          if (to !== 'home') setSorts({ ...sorts, [to]: order });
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
    content = parts.some((p) => p.count > 0)
      ? [faces, ...parts
          .filter((p) => p.count > 0)
          .map((p) => (
            <section key={p.key} className="mp-section" aria-label={strings.streaming.kinds[p.key]}>
              <h2 className="mp-heading-sm">{strings.streaming.kinds[p.key]}</h2>
              {p.grid}
            </section>
          ))]
      : nothing;
  } else {
    const [all, count, grid] =
      section === 'movies' ? [shelves.films.length, films.length, filmsGrid] : section === 'series' ? [shelves.series.length, series.length, seriesGrid] : [shelves.clips.length, clips.length, clipsGrid];
    content = all === 0 ? <EmptyState>{strings.streaming.views[section].empty}</EmptyState> : count === 0 ? nothing : grid;
  }

  return (
    <div className="mp-streaming" ref={root}>
      <div className="mp-page-controls">
        <div className="mp-page-head">
          <SegmentedControl options={SECTIONS} value={section} onChange={setSection} ariaLabel={strings.streaming.viewsLabel} />
        </div>
        {(section === 'movies' || section === 'series') && tabs.length > 0 && (
          <FilterChips
            variant="tabs"
            options={[
              { value: 'all', label: strings.streaming.allCategories },
              ...tabs.map((c) => ({ value: c, label: c === 'all' ? strings.streaming.allCategories : strings.streaming.categories[c] })),
            ]}
            value={category}
            onChange={(c: Category) => setPicked({ ...picked, [section]: c })}
            ariaLabel={strings.streaming.categoriesLabel}
          />
        )}
        <div className="mp-page-head">
          <Combobox
            variant="search"
            className="mp-search"
            value={query}
            onChange={setQuery}
            suggestions={suggestions}
            onPick={pick}
            placeholder={strings.streaming.search}
          />
          <LookButton />
          <AddButtons preset="movies" icons />
        </div>
        {section !== 'home' && (
          <div className="mp-page-head">
            <FilterChips options={WATCH_OPTIONS} value={watch} onChange={setWatch} ariaLabel={strings.streaming.watchLabel} />
            <SortMenu orders={orders} labels={strings.streaming.sorts} value={sort} onChange={(order) => setSorts({ ...sorts, [section]: order })} />
          </div>
        )}
      </div>
      {content}
    </div>
  );
}
