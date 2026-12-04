import { useMemo } from 'react';
import { IconFileVideo, TextButton, TitleTile, formatDuration } from '@pastel-studio/react';
import { strings } from '../strings';
import type { Play } from './history';
import { usePosters } from './library';
import { videoState, type FilmCollection } from './streaming';
import { VideoGrid } from './VideoPages';
import type { LibVideo } from './library';

type History = ReadonlyMap<string, Play>;

/** A collection as a tile: its name, how many of its films are here, and the posters of the first four. */
export function CollectionTile({ collection, id, onOpen }: { collection: FilmCollection; id?: string; onOpen: () => void }) {
  const posters = usePosters(useMemo(() => collection.films.slice(0, 4).map((f) => f.poster ?? f.backdrop ?? null), [collection]), 'tile');
  return (
    <TitleTile
      shape="poster"
      title={collection.name}
      subtitle={strings.collections.films(collection.films.length)}
      images={posters.filter((p): p is string => !!p)}
      icon={<IconFileVideo size={32} />}
      data-tile-id={id ?? `collection:${collection.id}`}
      onClick={onOpen}
    />
  );
}

/**
 * A collection's own page: the films of it that are in the library, in the order they came out. Simple, as
 * someone's page is: Back, its name and what there is of it, then the films.
 */
export function CollectionPage({ collection, history, onOpenFilm, onBack, backLabel }: {
  collection: FilmCollection;
  history: History;
  onOpenFilm: (film: LibVideo) => void;
  onBack: () => void;
  backLabel: string;
}) {
  const { films } = collection;
  const watched = films.filter((f) => videoState(f, history) === 'watched').length;
  const length = films.reduce((sum, f) => sum + (f.duration ?? 0), 0);
  const years = films.map((f) => f.year).filter((y): y is number => !!y);
  const span = years.length === 0 ? '' : Math.min(...years) === Math.max(...years) ? String(years[0]) : `${Math.min(...years)} to ${Math.max(...years)}`;
  return (
    <div className="mp-page">
      <div>
        <TextButton onClick={onBack} autoFocus>
          {backLabel}
        </TextButton>
      </div>
      <header className="mp-collection">
        <p className="mp-collection-kind">{strings.collections.one}</p>
        <h2>{collection.name}</h2>
        <p className="mp-person-facts">
          {[strings.collections.films(films.length), span, length > 0 ? formatDuration(length) : '', watched > 0 ? strings.collections.watched(watched, films.length) : ''].filter(Boolean).join(' · ')}
        </p>
      </header>
      <VideoGrid videos={films} history={history} label={collection.name} onOpen={onOpenFilm} />
    </div>
  );
}
