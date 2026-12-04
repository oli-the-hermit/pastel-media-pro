import { useCallback, useState, type ReactNode } from 'react';
import { CollectionPage } from './CollectionPage';
import { EpisodeTitle } from './EpisodePage';
import type { Play } from './history';
import type { LibVideo, Library } from './library';
import { PersonPage, type PersonRef } from './PersonPage';
import { seriesKey } from './saved';
import { collectionsOf, type Shelves } from './streaming';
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
 * Titles and people opened on pages of their own, over the page that opened them: a film's, a clip's or a series'
 * page, an episode's over its series', and someone's page or a collection's over that. `view` is what is open, or
 * nothing.
 */
export function useTitles({ library, shelves, history, backLabel }: { library: Library | null; shelves: Shelves; history: ReadonlyMap<string, Play>; backLabel: string }) {
  const [opened, setOpened] = useState<Opened | null>(null);
  const [person, setPerson] = useState<PersonRef | null>(null);
  /** A collection, by TMDB's number of it. */
  const [collection, setCollection] = useState<number | null>(null);
  const close = useCallback(() => setOpened(null), []);
  const openPerson = useCallback((p: PersonRef) => setPerson({ id: p.id, name: p.name, face: p.face }), []);
  const openCollection = useCallback((id: number) => setCollection(id), []);
  const go = (to: Opened) => {
    setPerson(null);
    setCollection(null);
    setOpened(to);
  };
  const films = library && collection !== null ? collectionsOf(shelves.films).find((c) => c.id === collection) : undefined;

  let view: ReactNode = null;
  if (films) {
    view = (
      <CollectionPage
        key={films.id}
        collection={films}
        history={history}
        onOpenFilm={(v) => go({ kind: 'video', id: v.id })}
        onBack={() => setCollection(null)}
        backLabel={opened ? strings.videos.backTitle : backLabel}
      />
    );
  } else if (library && person) {
    view = (
      <PersonPage
        key={person.id}
        person={person}
        films={shelves.films}
        series={shelves.series}
        history={history}
        onOpenFilm={(v) => go({ kind: 'video', id: v.id })}
        onOpenSeries={(s) => go({ kind: 'series', id: seriesKey(s) })}
        onBack={() => setPerson(null)}
        backLabel={strings.videos.backTitle}
      />
    );
  } else if (library && opened?.kind === 'video') {
    // The same film, even when another of its files is the best one now.
    const is = (v: LibVideo) => v.id === opened.id || hasFile(v, { id: opened.id });
    const video = shelves.films.find(is) ?? shelves.clips.find(is);
    // Marked as an episode: its series is what is open now, once the library has it.
    const marked = (key: string | null) => key && setOpened({ kind: 'series', id: key });
    if (video) {
      view = (
        <VideoTitle
          key={opened.id}
          video={video}
          films={shelves.films}
          onOpen={(v) => setOpened({ kind: 'video', id: v.id })}
          onPerson={openPerson}
          onCollection={openCollection}
          backLabel={backLabel}
          onBack={close}
          onMarked={marked}
        />
      );
    }
  } else if (library && opened?.kind === 'series') {
    const show = library.series.find((s) => seriesKey(s) === opened.id);
    const episode = opened.episode ? show?.episodes.find((e) => e.path === opened.episode) : undefined;
    const openEpisode = (e: LibVideo) => setOpened({ kind: 'series', id: opened.id, episode: e.path });
    if (show && episode) {
      view = (
        <EpisodeTitle
          key={episode.path}
          series={show}
          episode={episode}
          onOpen={openEpisode}
          onPerson={openPerson}
          onBack={() => setOpened({ kind: 'series', id: opened.id, season: seasonOf(episode) })}
          // Marked as something else: back to its series, which may have lost it.
          onMarked={() => setOpened({ kind: 'series', id: opened.id })}
        />
      );
    } else if (show) {
      view = <SeriesTitle key={opened.id} series={show} season={opened.season} backLabel={backLabel} onBack={close} onPerson={openPerson} onEpisode={openEpisode} />;
    }
  }
  return { opened, open: setOpened, openPerson, openCollection, view };
}
