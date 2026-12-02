import { useMemo } from 'react';
import { Button, HeroBanner, IconPlay, MediaRow, type HeroBannerItem } from '@pastel-studio/react';
import { strings } from '../strings';
import type { Play } from './history';
import { useFocuses } from './focus';
import { usePosters, type LibSeries, type LibVideo } from './library';
import { usePlayback } from './playback';
import { setSaved, useSaved } from './saved';
import { ROW_MAX, buildHome, categoryName, genresOf, hiddenOf, hideKey, videoName, videoState, type HomePick, type Shelves, type VideoSort } from './streaming';
import { savedTitles } from './watchlists';
import { titlesWith, useOrganise } from './organise';
import { SeriesTile, VideoTile, leftLabel, lengthOf } from './VideoPages';
import { SagaTile } from './SagaPage';

type History = ReadonlyMap<string, Play>;

/** A title to open on its page, and the tile (or button) the focus returns to when that page closes. */
export type OpenTitle = (title: { kind: 'video' | 'series'; id: string }, tileId: string) => void;

/** Where a row's "See all" goes: a shelf, in an order or on one of its categories. */
export type SeeAll = (shelf: 'movies' | 'series', how: { sort?: VideoSort; category?: string }) => void;

/** The banner moves on by itself this often (ms); it waits while the pointer or the focus is on it. */
const BANNER_EVERY = 10_000;

const nameOf = (p: HomePick) => (p.series ? p.series.title || strings.videos.unknownSeries : videoName(p.video));
const titleOf = (p: HomePick) => (p.series ? ({ kind: 'series', id: p.series.id } as const) : ({ kind: 'video', id: p.video.id } as const));
/** The picture of a suggestion: the video's own frame or poster, or its series' poster. */
// A wide picture first: the title's backdrop, a series' own, an episode's frame; a poster when there is none.
const artOf = (p: HomePick) => p.video.backdrop ?? p.series?.backdrop ?? p.video.still ?? p.video.poster ?? p.series?.poster;

/** A suggestion's facts on the banner: where a series is, or a film's year, length and genres; then what is left of it. */
function factsOf(p: HomePick, history: History): string[] {
  const left = leftLabel(p.video, history);
  if (p.series) {
    return [p.video.season != null ? strings.videos.season(p.video.season) : '', strings.videos.episodeRow(p.video.episode, p.video.episodeTitle), left].filter(Boolean);
  }
  return [p.video.year ? String(p.video.year) : '', lengthOf(p.video), genresOf(p.video).slice(0, 3).join(', '), left].filter(Boolean);
}

/**
 * Streaming's Home: a banner of a few titles (what was left part-way, what is new, what waits), then rows:
 * Continue watching, what was added last, what was saved, what was never watched, the best by score, the sagas, and
 * a row per category several films or series are of. A tile of Continue watching plays at once, where it was left;
 * every other tile opens its title's page. A row that is the start of a shelf has "See all".
 */
export function StreamingHome({ shelves, history, hero, onHero, onOpen, onSaga, onSeeAll, onCollection }: {
  shelves: Shelves;
  history: History;
  /** The banner's suggestion in view, kept by the page so it is still there after a title's page closes. */
  hero: number;
  onHero: (index: number) => void;
  onOpen: OpenTitle;
  /** Opens a saga's page; the tile the focus returns to when it closes. */
  onSaga: (id: number, tileId: string) => void;
  onSeeAll: SeeAll;
  /** Opens one of the person's own collections on its page. */
  onCollection?: (id: number) => void;
}) {
  const playback = usePlayback();
  const saved = useSaved();
  const home = useMemo(() => buildHome(shelves, history, hiddenOf(saved)), [shelves, history, saved]);
  const kept = useMemo(() => savedTitles([...saved.values()], shelves.films, shelves.series).slice(0, ROW_MAX), [saved, shelves]);
  // A collection the person pinned is a row of its own, with what it holds of the library.
  const org = useOrganise();
  const pinned = useMemo(
    () => org.collections.filter((c) => c.pinned).map((c) => ({ collection: c, titles: titlesWith(org, shelves, { collection: c.id }) })).filter((p) => p.titles.films.length + p.titles.series.length + p.titles.clips.length > 0),
    [org, shelves],
  );
  const art = usePosters(home.hero.map(artOf));
  const focuses = useFocuses(home.hero.map(artOf));

  const items: HeroBannerItem[] = home.hero.map((p, i) => ({
    id: p.id,
    overline: strings.streaming.home.reasons[p.reason],
    title: nameOf(p),
    facts: factsOf(p, history),
    summary: p.video.overview ?? undefined,
    image: art[i],
    imageFocus: focuses[i],
    actions: (
      <>
        <Button variant="primary" icon={<IconPlay />} onClick={() => playback.playVideo(p.video, { source: p.series && { series: p.series } })}>
          {videoState(p.video, history) === 'progress' ? strings.videos.resumeShort : strings.videos.play}
        </Button>
        <Button data-tile-id={`hero:${p.id}`} onClick={() => onOpen(titleOf(p), `hero:${p.id}`)}>
          {strings.streaming.home.details}
        </Button>
      </>
    ),
  }));

  const film = (row: string) => (v: LibVideo) => {
    const id = `${row}:${v.id}`;
    return <VideoTile key={v.id} video={v} history={history} id={id} quick onClick={() => onOpen({ kind: 'video', id: v.id }, id)} />;
  };
  const show = (row: string) => (s: LibSeries) => {
    const id = `${row}:${s.id}`;
    return <SeriesTile key={s.id} series={s} history={history} id={id} quick onClick={() => onOpen({ kind: 'series', id: s.id }, id)} />;
  };

  return (
    <div className="mp-home">
      <HeroBanner items={items} index={hero} onIndexChange={onHero} autoAdvance={BANNER_EVERY} ariaLabel={strings.streaming.home.banner} />
      {home.continuing.length > 0 && (
        <MediaRow title={strings.streaming.home.continuing}>
          {home.continuing.map((p) => (
            <VideoTile
              key={p.id}
              shape="wide"
              video={{ ...p.video, poster: p.video.poster ?? p.series?.poster }}
              history={history}
              id={`continue:${p.id}`}
              title={nameOf(p)}
              subtitle={[p.series ? strings.videos.episodeShort(p.video.season, p.video.episode) : '', leftLabel(p.video, history)].filter(Boolean).join(' · ') || undefined}
              quick={{ series: p.series, onOpen: () => onOpen(titleOf(p), `continue:${p.id}`), onHide: () => void setSaved('hide', hideKey(p), true).catch(() => {}) }}
              onClick={() => playback.playVideo(p.video, { source: p.series && { series: p.series } })}
            />
          ))}
        </MediaRow>
      )}
      {home.newFilms.length > 0 && (
        <MediaRow title={strings.streaming.home.newFilms} onSeeAll={() => onSeeAll('movies', { sort: 'added' })}>
          {home.newFilms.map(film('new-films'))}
        </MediaRow>
      )}
      {home.newSeries.length > 0 && (
        <MediaRow title={strings.streaming.home.newSeries} onSeeAll={() => onSeeAll('series', { sort: 'added' })}>
          {home.newSeries.map(show('new-series'))}
        </MediaRow>
      )}
      {pinned.map(({ collection, titles }) => (
        <MediaRow key={`collection-${collection.id}`} title={collection.name} onSeeAll={onCollection ? () => onCollection(collection.id) : undefined}>
          {[...titles.films.map(film(`collection-${collection.id}`)), ...titles.series.map(show(`collection-${collection.id}`)), ...titles.clips.map(film(`collection-${collection.id}`))].slice(0, ROW_MAX)}
        </MediaRow>
      ))}
      {kept.length > 0 && (
        <MediaRow title={strings.streaming.home.saved}>
          {kept.map((t) => (t.series ? show('saved')(t.series) : film('saved')(t.film)))}
        </MediaRow>
      )}
      {home.unwatched.length > 0 && (
        <MediaRow title={strings.streaming.home.unwatched}>
          {home.unwatched.map((p) => (p.series ? show('unwatched')(p.series) : film('unwatched')(p.video)))}
        </MediaRow>
      )}
      {home.topFilms.length > 0 && (
        <MediaRow title={strings.streaming.home.topFilms} onSeeAll={() => onSeeAll('movies', { sort: 'rating' })}>
          {home.topFilms.map(film('top-films'))}
        </MediaRow>
      )}
      {home.topSeries.length > 0 && (
        <MediaRow title={strings.streaming.home.topSeries} onSeeAll={() => onSeeAll('series', { sort: 'rating' })}>
          {home.topSeries.map(show('top-series'))}
        </MediaRow>
      )}
      {home.sagas.length > 0 && (
        <MediaRow title={strings.sagas.row}>
          {home.sagas.map((c) => (
            <SagaTile key={c.id} saga={c} onOpen={() => onSaga(c.id, `saga:${c.id}`)} />
          ))}
        </MediaRow>
      )}
      {home.genres.map(({ category, films }) => (
        <MediaRow key={`films-${category}`} title={strings.streaming.home.films(categoryName(category))} onSeeAll={() => onSeeAll('movies', { category })}>
          {films.map(film(`films-${category}`))}
        </MediaRow>
      ))}
      {home.seriesGenres.map(({ category, series }) => (
        <MediaRow key={`series-${category}`} title={strings.streaming.home.series(categoryName(category))} onSeeAll={() => onSeeAll('series', { category })}>
          {series.map(show(`series-${category}`))}
        </MediaRow>
      ))}
    </div>
  );
}
