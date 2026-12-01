import { useCallback, useState, type ReactNode } from 'react';
import type { Play } from './history';
import type { LibVideo, Library } from './library';
import { PersonPage, type PersonRef } from './PersonPage';
import { seriesKey } from './saved';
import type { Shelves } from './streaming';
import { strings } from '../strings';
import { SeriesTitle, VideoTitle } from './VideoPages';

/** A title open on its own page: a film or a clip by its id, a series by its key (its id changes with the library). */
export type Opened = { kind: 'video' | 'series'; id: string };

/**
 * Titles and people opened on pages of their own, over the page that opened them: a film's, a clip's or a series'
 * page, and someone's page over that. `view` is what is open, or nothing.
 */
export function useTitles({ library, shelves, history, backLabel }: { library: Library | null; shelves: Shelves; history: ReadonlyMap<string, Play>; backLabel: string }) {
  const [opened, setOpened] = useState<Opened | null>(null);
  const [person, setPerson] = useState<PersonRef | null>(null);
  const close = useCallback(() => setOpened(null), []);
  const openPerson = useCallback((p: PersonRef) => setPerson({ id: p.id, name: p.name, face: p.face }), []);
  const go = (to: Opened) => {
    setPerson(null);
    setOpened(to);
  };

  let view: ReactNode = null;
  if (library && person) {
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
    const is = (v: LibVideo) => v.id === opened.id || !!v.versions?.some((x) => x.id === opened.id);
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
          backLabel={backLabel}
          onBack={close}
          onMarked={marked}
        />
      );
    }
  } else if (library && opened?.kind === 'series') {
    const show = library.series.find((s) => seriesKey(s) === opened.id);
    if (show) view = <SeriesTitle key={opened.id} series={show} backLabel={backLabel} onBack={close} onPerson={openPerson} />;
  }
  return { opened, open: setOpened, openPerson, view };
}
