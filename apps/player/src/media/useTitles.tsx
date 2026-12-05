import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { SagaPage } from './SagaPage';
import { EpisodeTitle } from './EpisodePage';
import type { Play } from './history';
import type { LibVideo, Library } from './library';
import { useOrganise } from './organise';
import { OrganisedPage } from './OrganisedPage';
import { PersonPage, type PersonRef } from './PersonPage';
import { seriesKey } from './saved';
import { sagasOf, type Shelves } from './streaming';
import { strings } from '../strings';
import { SeriesTitle, VideoTitle, seasonOf } from './VideoPages';
import { hasFile } from './parts';

/**
 * A title open on its own page: a film or a clip by its id, a series by its key (its id changes with the library).
 * A series may have one of its episodes open on a page of its own (by its file's path), or be come back to from
 * one, on that episode's season.
 */
export type Opened = { kind: 'video' | 'series'; id: string; episode?: string; season?: number };

/**
 * One page over another: a title's, someone's, a saga's (by TMDB's number of it), or one of the person's own labels
 * or collections; `from` is the tile that opened it.
 */
type Layer = (Opened | { kind: 'person'; person: PersonRef } | { kind: 'saga'; id: number } | { kind: 'label'; name: string } | { kind: 'collection'; id: number }) & { from?: string };

/** How long a page that shows again is watched for the tile that was opened from it. */
const LATE_TILE_MS = 3000;

/** The tile (or button) with this id, in the page these titles are opened over. */
function tileOf(within: ParentNode, id: string): HTMLElement | undefined {
  return Array.from(within.querySelectorAll<HTMLElement>(`[data-tile-id="${CSS.escape(id)}"]`)).find((el) => !el.closest('[hidden], [inert]'));
}

/**
 * Titles, people, sagas, labels and collections opened on pages of their own, one over another, over the page that opened the first:
 * a film's page, someone of its cast over it, another of their films over that. Back leaves the page on top and
 * shows the one under it, with the focus on the tile that was opened (a keyboard user keeps their place). An
 * episode's page takes the place of its series' and gives it back. `view` is the page on top, or nothing.
 */
export function useTitles({ library, shelves, history, backLabel }: { library: Library | null; shelves: Shelves; history: ReadonlyMap<string, Play>; backLabel: string }) {
  const [layers, setLayers] = useState<Layer[]>([]);
  const over = useRef<HTMLDivElement | null>(null);
  // Where these pages are drawn: the tab's own element, which stays while its pages change. Another tab that is
  // hidden keeps tiles of the same titles, with the same ids, so a tile is only looked for in here.
  const host = useRef<HTMLElement | null>(null);
  const hold = useCallback((el: HTMLDivElement | null) => {
    over.current = el;
    if (el?.parentElement) host.current = el.parentElement;
  }, []);
  const returnTo = useRef<string | null>(null);
  const top = layers.length > 0 ? layers[layers.length - 1] : null;

  const push = useCallback((layer: Layer, from?: string) => setLayers((under) => [...under, { ...layer, from }]), []);
  /** Another page in the place of the one on top: Back still returns to where that one was opened. */
  const swap = useCallback((to: Opened) => setLayers((all) => [...all.slice(0, -1), { ...to, from: all[all.length - 1]?.from }]), []);
  const back = () => {
    returnTo.current = top?.from ?? null;
    setLayers(layers.slice(0, -1));
  };
  const open = useCallback((title: Opened, from?: string) => push(title, from), [push]);
  const openPerson = useCallback((p: PersonRef, from?: string) => push({ kind: 'person', person: { id: p.id, name: p.name, face: p.face } }, from ?? `person:${p.id}`), [push]);
  const openSaga = useCallback((id: number, from?: string) => push({ kind: 'saga', id }, from), [push]);
  const openLabel = useCallback((name: string, from?: string) => push({ kind: 'label', name }, from ?? `label:${name}`), [push]);
  const openCollection = useCallback((id: number, from?: string) => push({ kind: 'collection', id }, from ?? `collection:${id}`), [push]);
  const org = useOrganise();

  // The page that shows again gets the focus back on the tile that was opened from it, once it is drawn. A tile
  // that is drawn a moment later (a title's cast is read first) still gets it, unless the focus has moved meanwhile.
  useEffect(() => {
    const id = returnTo.current;
    if (id === null) return;
    returnTo.current = null;
    const find = () => tileOf(over.current ?? host.current ?? document, id);
    const tile = find();
    if (tile) return tile.focus();
    const held = document.activeElement;
    const stop = () => {
      watch.disconnect();
      window.clearTimeout(timer);
    };
    const watch = new MutationObserver(() => {
      const late = find();
      if (!late) return;
      stop();
      if (document.activeElement === held || document.activeElement === document.body) late.focus();
    });
    const timer = window.setTimeout(stop, LATE_TILE_MS);
    watch.observe(host.current ?? document.body, { childList: true, subtree: true });
    return stop;
  }, [layers]);

  // Back, from the page on top: where the first one was opened, or just back.
  const label = layers.length > 1 ? strings.videos.backTitle : backLabel;
  const film = (v: LibVideo) => push({ kind: 'video', id: v.id }, v.id);

  let view: ReactNode = null;
  if (!library || !top) {
    view = null;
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
    // The same film, even when another of its files is the best one now.
    const is = (v: LibVideo) => v.id === top.id || hasFile(v, { id: top.id });
    const video = shelves.films.find(is) ?? shelves.clips.find(is);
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
          onLabel={openLabel}
          onCollection={openCollection}
          backLabel={label}
          onBack={back}
          onMarked={marked}
        />
      );
    }
  } else {
    const show = shelves.series.find((s) => seriesKey(s) === top.id);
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
          onBack={() => swap({ kind: 'series', id: top.id, season: seasonOf(episode) })}
          // Marked as something else: back to its series, which may have lost it.
          onMarked={() => swap({ kind: 'series', id: top.id })}
        />
      );
    } else if (show) {
      view = (
        <SeriesTitle key={`series:${top.id}`} series={show} season={top.season} backLabel={label} onBack={back} onPerson={openPerson} onEpisode={openEpisode} onLabel={openLabel} onCollection={openCollection} />
      );
    }
  }

  // A page whose title, person's titles or saga the library no longer has: the one under it shows.
  const gone = !!library && !!top && view === null;
  useEffect(() => {
    if (gone) setLayers((all) => all.slice(0, -1));
  }, [gone]);

  return {
    /** How many pages are open, one over another. */
    depth: layers.length,
    open,
    openPerson,
    openSaga,
    openLabel,
    openCollection,
    back,
    view: view === null ? null : (
      <div className="mp-over" ref={hold}>
        {view}
      </div>
    ),
  };
}
