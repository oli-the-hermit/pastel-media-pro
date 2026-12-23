import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { CategoryPage, NEW_CATEGORY, type CategoryState } from './CategoryPage';
import { SagaPage } from './SagaPage';
import { EpisodeTitle } from './EpisodePage';
import type { Play } from './history';
import type { LibVideo, Library } from './library';
import { useOrganise } from './organise';
import { OrganisedPage } from './OrganisedPage';
import { PageHistory } from './PageNav';
import { PersonPage, type PersonRef } from './PersonPage';
import { seriesKey } from './saved';
import { categoryName, sagasOf, shelfOf, videoName, type Shelves } from './streaming';
import { strings } from '../strings';
import { SeriesTitle, VideoTitle, seasonOf } from './VideoPages';
import { hasFile } from './parts';
import { OpenWatchlist } from './WatchlistPages';
import { useWatchlists, type WatchTitle } from './watchlists';

/**
 * A title open on its own page: a film or a clip by its id, a series by its key (its id changes with the library).
 * A series may have one of its episodes open on a page of its own (by its file's path), or be come back to from
 * one, on that episode's season.
 */
export type Opened = { kind: 'video' | 'series'; id: string; episode?: string; season?: number };

/** A shelf of Streaming, and what it is narrowed to: where a title's parent links lead. */
export type ShelfLink = (shelf: 'movies' | 'series' | 'clips' | 'verticals', category: string) => void;

type Page = Opened | { kind: 'category'; shelf: 'movies' | 'series'; key: string; state?: CategoryState } | { kind: 'person'; person: PersonRef } | { kind: 'saga'; id: number } | { kind: 'label'; name: string } | { kind: 'collection'; id: number } | { kind: 'watchlist'; id: number };

/**
 * One page over another: a title's, someone's, a category's (with how it was left), a saga's (by TMDB's number of
 * it), one of the person's own labels, collections or watchlists; `from` is the tile that opened it, `scroll` how far the page under it was scrolled then.
 */
type Layer = Page & { from?: string; scroll?: number };

/**
 * The pages that were open when a link led away from them, to another place of the tab (a shelf on a category):
 * `go` shows that place and returns how to undo it. `name` is the place it led away from, when no page was open
 * there, and `from` what was pressed. `before` is the jump made before this one, if its pages are still to be come
 * back to.
 */
type Jump = { layers: Layer[]; scroll: number; go: () => () => void; undo: () => void; name?: string; from?: string; before: Jump | null };

/** What Back left, for Forward: a page (put on top, or in the top one's place), or a jump away from these pages. */
type Ahead = { layer: Layer; swap?: boolean } | { jump: Jump };

/** How long a page that shows again is watched for the tile that was opened from it, and for its full height. */
const LATE_TILE_MS = 3000;
/** What the person does that ends putting a page where it was: from then on its place is theirs. */
const GIVE_UP = ['wheel', 'pointerdown', 'keydown', 'touchstart'] as const;

/** What scrolls every page: the shell's main area (the design system's `AppShell`). */
const MAIN = '.ps-app-shell-main';

/** The element that scrolls the page that shows (or the one `from` is in). */
export function pageScroller(from?: Element | null): HTMLElement | null {
  return (from ?? document.querySelector('[data-mp-page="active"]'))?.closest<HTMLElement>(MAIN) ?? document.querySelector<HTMLElement>(MAIN);
}

/**
 * The place of pages that open one over another (`depth`: how many are open): one that opens starts at its top, and
 * Back returns to where the page under it was scrolled. Call what it returns just before another page opens.
 */
export function usePlaces(depth: number): () => void {
  const left = useRef<number[]>([]);
  const was = useRef(depth);
  useLayoutEffect(() => {
    const deeper = depth > was.current;
    if (depth === was.current) return;
    was.current = depth;
    const main = pageScroller();
    if (main) main.scrollTop = deeper ? 0 : (left.current[depth] ?? 0);
  }, [depth]);
  return () => {
    left.current[depth] = pageScroller()?.scrollTop ?? 0;
  };
}

/** The tile (or button) with this id, in the page these titles are opened over; `row:` and its name is a row's "See all". */
function tileOf(within: ParentNode, id: string): HTMLElement | undefined {
  const at = id.startsWith('row:') ? `[data-row-id="${CSS.escape(id.slice(4))}"] .ps-media-row-see-all` : `[data-tile-id="${CSS.escape(id)}"]`;
  return Array.from(within.querySelectorAll<HTMLElement>(at)).find((el) => !el.closest('[hidden], [inert]'));
}

/**
 * Titles, people, categories, sagas, labels, collections and watchlists opened on pages of their own, one over another, over the
 * page that opened the first: a film's page, someone of its cast over it, another of their films over that. Back
 * leaves the page on top and shows the one under it, scrolled where it was, with the focus on the tile that was
 * opened (a keyboard user keeps their place); Forward returns to the page Back just left, until something new is
 * opened (ux.md §6, 2026-12-10). An episode's page takes the place of its series' and gives it back. A link that
 * leads away from these pages (`toShelf`: a title's section, a kind of clip; `leave`: a row's "See all") is one step of
 * the same history. `view` is
 * the page on top, or nothing.
 */
export function useTitles({ library, shelves, history, backLabel, toShelf }: {
  library: Library | null;
  shelves: Shelves;
  history: ReadonlyMap<string, Play>;
  backLabel: string;
  /** Shows a shelf on a category, and returns how to undo that: where a title's parent links lead. */
  toShelf?: (shelf: 'movies' | 'series' | 'clips' | 'verticals', category: string) => () => void;
}) {
  const [layers, setLayers] = useState<Layer[]>([]);
  const [ahead, setAhead] = useState<Ahead[]>([]);
  const [left, setLeft] = useState<Jump | null>(null);
  const over = useRef<HTMLDivElement | null>(null);
  // Where these pages are drawn: the tab's own element, which stays while its pages change. Another tab that is
  // hidden keeps tiles of the same titles, with the same ids, so a tile is only looked for in here.
  const host = useRef<HTMLElement | null>(null);
  const hold = useCallback((el: HTMLDivElement | null) => {
    over.current = el;
    if (el?.parentElement) host.current = el.parentElement;
  }, []);
  const returnTo = useRef<string | null>(null);
  /** A link led to another place of the tab: the focus goes to the Back that returns from it. */
  const toRootBack = useRef(false);
  /** How far the page that shows next is scrolled: a page that opens starts at its top, one come back to where it was. */
  const place = useRef<number | null>(null);
  const scroller = useCallback(() => pageScroller(host.current), []);
  const top = layers.length > 0 ? layers[layers.length - 1] : null;

  const push = useCallback(
    (page: Page, from?: string) => {
      const scroll = scroller()?.scrollTop ?? 0;
      place.current = 0;
      setAhead([]);
      setLayers((under) => [...under, { ...page, from, scroll }]);
    },
    [scroller],
  );
  /** Another page in the place of the one on top: Back still returns to where that one was opened. */
  const swap = useCallback((to: Opened) => {
    place.current = 0;
    setAhead([]);
    setLayers((all) => [...all.slice(0, -1), { ...to, from: all[all.length - 1]?.from, scroll: all[all.length - 1]?.scroll }]);
  }, []);
  const back = () => {
    if (!top) return;
    returnTo.current = top.from ?? null;
    place.current = top.scroll ?? null;
    setAhead([...ahead, { layer: top }]);
    setLayers(layers.slice(0, -1));
  };
  /** From an episode back to its series, on that episode's season: Forward returns to the episode. */
  const leaveEpisode = (to: Opened) => {
    if (!top) return;
    place.current = 0;
    setAhead([...ahead, { layer: top, swap: true }]);
    setLayers([...layers.slice(0, -1), { ...to, from: top.from, scroll: top.scroll }]);
  };
  /** Leaves these pages for another place of the tab: one step, which Back there takes back. */
  const jump = (go: () => () => void, name?: string, from?: string) => {
    const scroll = scroller()?.scrollTop ?? 0;
    const undo = go();
    place.current = 0;
    toRootBack.current = true;
    setLeft({ layers, scroll, go, undo, name, from, before: left });
    setAhead([]);
    setLayers([]);
  };
  /** With no page open: back to the pages a link led away from. */
  const backFromJump = () => {
    if (!left) return;
    left.undo();
    place.current = left.scroll;
    returnTo.current = left.from ?? null;
    setAhead([...ahead, { jump: left }]);
    setLayers(left.layers);
    setLeft(left.before);
  };
  /** Closes every page (a section was chosen): how far the page under them was scrolled, or nothing when none was open. */
  const closeAll = (): number | undefined => {
    if (layers.length === 0) return undefined;
    place.current = null;
    setLayers([]);
    return layers[0].scroll ?? 0;
  };
  const forward = () => {
    const next = ahead[ahead.length - 1];
    if (!next) return;
    setAhead(ahead.slice(0, -1));
    place.current = 0;
    if ('jump' in next) {
      toRootBack.current = true;
      setLeft({ ...next.jump, undo: next.jump.go(), before: left });
      setLayers([]);
    } else if (next.swap) {
      setLayers([...layers.slice(0, -1), next.layer]);
    } else {
      setLayers([...layers, { ...next.layer, scroll: scroller()?.scrollTop ?? 0 }]);
    }
  };
  const open = useCallback((title: Opened, from?: string) => push(title, from), [push]);
  const openPerson = useCallback((p: PersonRef, from?: string) => push({ kind: 'person', person: { id: p.id, name: p.name, face: p.face } }, from ?? `person:${p.id}`), [push]);
  const openSaga = useCallback((id: number, from?: string) => push({ kind: 'saga', id }, from), [push]);
  const openCategory = useCallback((shelf: 'movies' | 'series', key: string, from?: string) => push({ kind: 'category', shelf, key }, from), [push]);
  const openLabel = useCallback((name: string, from?: string) => push({ kind: 'label', name }, from ?? `label:${name}`), [push]);
  const openCollection = useCallback((id: number, from?: string) => push({ kind: 'collection', id }, from ?? `collection:${id}`), [push]);
  const openWatchlist = useCallback((id: number, from?: string) => push({ kind: 'watchlist', id }, from ?? `watchlist:${id}`), [push]);
  const org = useOrganise();
  const watchlists = useWatchlists();

  // The page that shows next is scrolled where it should be, before it is seen. A page whose parts are read first
  // (a title's cast and rows) is not that tall yet: it is scrolled there as it grows, until the person scrolls or
  // presses something themselves.
  useLayoutEffect(() => {
    const to = place.current;
    if (to === null) return;
    place.current = null;
    const el = scroller();
    if (!el) return;
    el.scrollTop = to;
    if (el.scrollTop >= to - 1) return;
    const stop = () => {
      grown.disconnect();
      sized?.disconnect();
      window.clearTimeout(timer);
      for (const type of GIVE_UP) window.removeEventListener(type, stop, true);
    };
    const again = () => {
      el.scrollTop = to;
      if (el.scrollTop >= to - 1) stop();
    };
    // What is added to the page, and what changes its height without adding anything (a picture that arrives).
    const grown = new MutationObserver(again);
    const sized = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(again);
    const timer = window.setTimeout(stop, LATE_TILE_MS);
    grown.observe(el, { childList: true, subtree: true });
    for (const child of Array.from(el.children)) sized?.observe(child);
    for (const type of GIVE_UP) window.addEventListener(type, stop, true);
    return stop;
  }, [layers, scroller]);

  // The page that shows again gets the focus back on the tile that was opened from it, once it is drawn. A tile
  // that is drawn a moment later (a title's cast is read first) still gets it, unless the focus has moved meanwhile.
  useEffect(() => {
    if (toRootBack.current) {
      toRootBack.current = false;
      // No page was opened yet when a row's "See all" is the first thing pressed: the tab that shows, then.
      (host.current ?? document.querySelector('[data-mp-page="active"]') ?? document).querySelector<HTMLElement>('[data-back]')?.focus({ preventScroll: true });
    }
    const id = returnTo.current;
    if (id === null) return;
    returnTo.current = null;
    const find = () => tileOf(over.current ?? host.current ?? document, id);
    // The page is where it was left: a tile that is in view is not scrolled to again.
    const focus = (tile: HTMLElement) => {
      const [box, at] = [scroller()?.getBoundingClientRect(), tile.getBoundingClientRect()];
      tile.focus({ preventScroll: !!box && at.height > 0 && at.top >= box.top && at.bottom <= box.bottom });
    };
    const tile = find();
    if (tile) return focus(tile);
    const held = document.activeElement;
    const stop = () => {
      watch.disconnect();
      window.clearTimeout(timer);
    };
    const watch = new MutationObserver(() => {
      const late = find();
      if (!late) return;
      stop();
      if (document.activeElement === held || document.activeElement === document.body) focus(late);
    });
    const timer = window.setTimeout(stop, LATE_TILE_MS);
    watch.observe(host.current ?? document.body, { childList: true, subtree: true });
    return stop;
  }, [layers, scroller]);

  // The same film, even when another of its files is the best one now.
  const videoOf = (id: string) => {
    const is = (v: LibVideo) => v.id === id || hasFile(v, { id });
    return shelves.films.find(is) ?? shelves.clips.find(is) ?? shelves.verticals.find(is);
  };
  // A series is kept by its key: its id is its place in the list, which changes with the library.
  const keyOf = (id: string) => {
    const show = shelves.series.find((s) => s.id === id);
    return show ? seriesKey(show) : id;
  };
  const seriesOf = (key: string) => shelves.series.find((s) => seriesKey(s) === key);
  /** What a page is called, for the Back button of the page over it. */
  const nameOf = (page: Page | undefined): string | undefined => {
    if (!page) return undefined;
    if (page.kind === 'video') {
      const video = videoOf(page.id);
      return video && videoName(video);
    }
    if (page.kind === 'series') {
      const show = seriesOf(page.id);
      return show && (show.title || strings.videos.unknownSeries);
    }
    if (page.kind === 'person') return page.person.name;
    if (page.kind === 'category') return categoryName(page.key);
    if (page.kind === 'saga') return sagasOf(shelves.films).find((c) => c.id === page.id)?.name;
    if (page.kind === 'label') return page.name;
    if (page.kind === 'collection') return org.collections.find((c) => c.id === page.id)?.name;
    return watchlists.find((w) => w.id === page.id)?.name;
  };
  // Back, from the page on top: the name of the page under it, or where the first one was opened.
  const label = layers.length > 1 ? (nameOf(layers[layers.length - 2]) ?? strings.videos.backTitle) : backLabel;
  const film = (v: LibVideo) => push({ kind: 'video', id: v.id }, v.id);
  // A category has a page of its own; the whole of a shelf, a kind of clip and a group of upright videos are places of the tab.
  const onShelf: ShelfLink | undefined = toShelf ? (shelf, category) => (shelf === 'clips' || shelf === 'verticals' || category === 'all' ? jump(() => toShelf(shelf, category)) : openCategory(shelf, category)) : undefined;

  let view: ReactNode = null;
  if (!library || !top) {
    view = null;
  } else if (top.kind === 'category') {
    const { shelf, key, state = NEW_CATEGORY } = top;
    const there = shelfOf(shelves, shelf, key);
    if (there.films.length + there.series.length > 0) {
      view = (
        <CategoryPage
          key={`category:${shelf}:${key}`}
          shelf={shelf}
          category={key}
          shelves={shelves}
          history={history}
          state={state}
          onState={(change) => setLayers((all) => all.map((l, i) => (i === all.length - 1 && l.kind === 'category' ? { ...l, state: { ...(l.state ?? NEW_CATEGORY), ...change } } : l)))}
          onOpen={(title, from) => push(title.kind === 'video' ? title : { kind: 'series', id: keyOf(title.id) }, from)}
          onSaga={openSaga}
          onBack={back}
          backLabel={label}
        />
      );
    }
  } else if (top.kind === 'saga') {
    const saga = sagasOf(shelves.films).find((c) => c.id === top.id);
    if (saga) view = <SagaPage key={`saga:${saga.id}`} saga={saga} history={history} onOpenFilm={film} onBack={back} backLabel={label} />;
  } else if (top.kind === 'label' || top.kind === 'collection') {
    // One that was deleted while its page was open has no page any more.
    const there = top.kind === 'label' ? org.labels.some((l) => l.name.toLocaleLowerCase() === top.name.toLocaleLowerCase()) : org.collections.some((c) => c.id === top.id);
    if (there) {
      view = (
        <OrganisedPage
          key={top.kind === 'label' ? `label:${top.name}` : `collection:${top.id}`}
          by={top.kind === 'label' ? { label: top.name } : { collection: top.id }}
          shelves={shelves}
          history={history}
          onOpenFilm={film}
          onOpenSeries={(s) => push({ kind: 'series', id: seriesKey(s) }, s.id)}
          onBack={back}
          backLabel={label}
        />
      );
    }
  } else if (top.kind === 'watchlist') {
    // A list deleted while its page is open: back to the lists.
    const list = watchlists.find((w) => w.id === top.id);
    const openTitle = (t: WatchTitle) => push(t.film ? { kind: 'video', id: t.film.id } : { kind: 'series', id: seriesKey(t.series) }, `watch:${t.item.kind}:${t.item.key}`);
    if (list) view = <OpenWatchlist key={`watchlist:${list.id}`} list={list} shelves={shelves} onOpen={openTitle} onBack={back} backLabel={label} />;
  } else if (top.kind === 'person') {
    view = (
      <PersonPage
        key={`person:${top.person.id}`}
        person={top.person}
        films={shelves.films}
        series={shelves.series}
        history={history}
        onOpenFilm={film}
        onOpenSeries={(s) => push({ kind: 'series', id: seriesKey(s) }, s.id)}
        onBack={back}
        backLabel={label}
      />
    );
  } else if (top.kind === 'video') {
    const video = videoOf(top.id);
    // Marked as an episode: its series is what is open now, once the library has it.
    const marked = (key: string | null) => key && swap({ kind: 'series', id: key });
    if (video) {
      view = (
        <VideoTitle
          key={`video:${top.id}`}
          video={video}
          films={shelves.films}
          onOpen={film}
          onPerson={openPerson}
          onSaga={openSaga}
          onShelf={onShelf}
          onLabel={openLabel}
          onCollection={openCollection}
          backLabel={label}
          onBack={back}
          onMarked={marked}
        />
      );
    }
  } else {
    const show = seriesOf(top.id);
    // The same episode, whichever of its copies it is shown by now.
    const episode = top.episode ? show?.episodes.find((e) => hasFile(e, { path: top.episode })) : undefined;
    const openEpisode = (e: LibVideo) => swap({ kind: 'series', id: top.id, episode: e.path });
    if (show && episode) {
      view = (
        <EpisodeTitle
          key={top.episode}
          series={show}
          episode={episode}
          onOpen={openEpisode}
          onPerson={openPerson}
          onBack={() => leaveEpisode({ kind: 'series', id: top.id, season: seasonOf(episode) })}
          // Marked as something else: back to its series, which may have lost it.
          onMarked={() => swap({ kind: 'series', id: top.id })}
        />
      );
    } else if (show) {
      view = (
        <SeriesTitle
          key={`series:${top.id}`}
          series={show}
          season={top.season}
          backLabel={label}
          onBack={back}
          onPerson={openPerson}
          onEpisode={openEpisode}
          onShelf={onShelf}
          onLabel={openLabel}
          onCollection={openCollection}
          // All its episodes joined another series: that one is what is open now. Said to be films, clips or extras:
          // the series is gone, and the page under this one shows.
          onMarked={(key) => key && key !== top.id && swap({ kind: 'series', id: key })}
        />
      );
    }
  }

  // A page whose title, person's titles or saga the library no longer has: the one under it shows.
  const gone = !!library && !!top && view === null;
  useEffect(() => {
    if (gone) setLayers((all) => all.slice(0, -1));
  }, [gone]);

  const forth = ahead.length > 0 ? forward : undefined;
  return {
    /** How many pages are open, one over another. */
    depth: layers.length,
    open,
    openPerson,
    openSaga,
    openCategory,
    openLabel,
    openCollection,
    openWatchlist,
    back,
    closeAll,
    /** Shows another place of the tab: Back there returns to this one, which `name` is, with the focus on `from`. */
    leave: jump,
    /** Returns to the page Back just left; nothing while nothing is ahead. */
    forward: forth,
    /** Somewhere new was gone to without a page (another section): what was ahead is forgotten, and a way back to no page. */
    forget: useCallback(() => {
      setAhead((was) => (was.length > 0 ? [] : was));
      setLeft((was) => {
        let to = was;
        while (to && to.layers.length === 0) to = to.before;
        return to;
      });
    }, []),
    /** With no page open: the way back to the pages a link led away from, and what the top one of them is called. */
    rootBack: !top && left ? { run: backFromJump, name: nameOf(left.layers[left.layers.length - 1]) ?? left.name } : undefined,
    view: view === null ? null : (
      <PageHistory.Provider value={{ forward: forth }}>
        <div className="mp-over" ref={hold}>
          {view}
        </div>
      </PageHistory.Provider>
    ),
  };
}
