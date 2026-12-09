import { useMemo } from 'react';
import { BrowseLayout, IconFileVideo, TextButton, TitleTile, Toolbar, formatDuration } from '@pastel-studio/react';
import { strings } from '../strings';
import type { Play } from './history';
import { usePosters } from './library';
import { videoState, type Saga } from './streaming';
import { VideoGrid } from './VideoPages';
import type { LibVideo } from './library';

type History = ReadonlyMap<string, Play>;

/** A saga as a tile: its name, how many of its films are here, and the posters of the first four. */
export function SagaTile({ saga, id, onOpen }: { saga: Saga; id?: string; onOpen: () => void }) {
  const posters = usePosters(useMemo(() => saga.films.slice(0, 4).map((f) => f.poster ?? f.backdrop ?? null), [saga]), 'tile');
  return (
    <TitleTile
      shape="poster"
      title={saga.name}
      subtitle={strings.sagas.films(saga.films.length)}
      images={posters.filter((p): p is string => !!p)}
      icon={<IconFileVideo size={32} />}
      data-tile-id={id ?? `saga:${saga.id}`}
      onClick={onOpen}
    />
  );
}

/**
 * A saga's own page: the films of it that are in the library, in the order they came out. Simple, as
 * someone's page is: Back, its name and what there is of it, then the films.
 */
export function SagaPage({ saga, history, onOpenFilm, onBack, backLabel }: {
  saga: Saga;
  history: History;
  onOpenFilm: (film: LibVideo) => void;
  onBack: () => void;
  backLabel: string;
}) {
  const { films } = saga;
  const watched = films.filter((f) => videoState(f, history) === 'watched').length;
  const length = films.reduce((sum, f) => sum + (f.duration ?? 0), 0);
  const years = films.map((f) => f.year).filter((y): y is number => !!y);
  const span = years.length === 0 ? '' : Math.min(...years) === Math.max(...years) ? String(years[0]) : `${Math.min(...years)} to ${Math.max(...years)}`;
  // A shelf (ux.md §6, the restyle): Back in the toolbar card; what it is, its name and its films in the content card.
  return (
    <BrowseLayout
      label={saga.name}
      toolbar={
        <Toolbar label={strings.sagas.controls} className="mp-toolbar">
          <TextButton onClick={onBack} autoFocus data-back>
            {backLabel}
          </TextButton>
        </Toolbar>
      }
    >
      <div className="mp-parts">
        <header className="mp-saga">
          <p className="mp-saga-kind">{strings.sagas.one}</p>
          <h2>{saga.name}</h2>
          <p className="mp-person-facts">
            {[strings.sagas.films(films.length), span, length > 0 ? formatDuration(length) : '', watched > 0 ? strings.sagas.watched(watched, films.length) : ''].filter(Boolean).join(' · ')}
          </p>
        </header>
        <VideoGrid videos={films} history={history} label={saga.name} onOpen={onOpenFilm} />
      </div>
    </BrowseLayout>
  );
}
