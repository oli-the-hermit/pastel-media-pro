import { useMemo } from 'react';
import { Button, HeroBanner, IconPlay, MediaRow, type HeroBannerItem } from '@pastel-studio/react';
import { strings } from '../strings';
import { useFocuses } from './focus';
import type { Play } from './history';
import { usePosters, type LibSeries, type LibVideo } from './library';
import { titlesWith, useOrganise, type Collection } from './organise';
import { usePlayback } from './playback';
import { SagaTile } from './SagaPage';
import { setSaved, useSaved } from './saved';
import { ROW_MAX, genresOf, hideKey, videoName, videoState, type HomePick, type Saga, type Shelves, type VideoSort } from './streaming';
import { SeriesTile, VideoTile, leftLabel, lengthOf } from './VideoPages';
import { savedTitles } from './watchlists';

type History = ReadonlyMap<string, Play>;

/** A title to open on its page, and the tile (or button) the focus returns to when that page closes. */
export type OpenTitle = (title: { kind: 'video' | 'series'; id: string }, tileId: string) => void;

/** Where a row's "See all" goes: a shelf's grid in an order or with what was saved, or a category's page; `from` is that row. */
export type SeeAll = (shelf: 'movies' | 'series', how: { sort?: VideoSort; saved?: boolean; category?: string }, from: string) => void;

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

/** The banner of Home and of a category's page: a few titles, one at a time, each with Play and Details. */
export function TitleBanner({ picks, history, index, onIndex, onOpen }: {
  picks: HomePick[];
  history: History;
  /** The suggestion in view, kept by the page so it is still there after a title's page closes. */
  index: number;
  onIndex: (index: number) => void;
  onOpen: OpenTitle;
}) {
  const playback = usePlayback();
  const art = usePosters(picks.map(artOf));
  const focuses = useFocuses(picks.map(artOf));
  const items: HeroBannerItem[] = picks.map((p, i) => ({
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
  return <HeroBanner items={items} index={index} onIndexChange={onIndex} autoAdvance={BANNER_EVERY} ariaLabel={strings.streaming.home.banner} />;
}

/** Continue watching: a tile plays at once, where it was left. Nothing without any. */
export function ContinueRow({ picks, history, onOpen }: { picks: HomePick[]; history: History; onOpen: OpenTitle }) {
  const playback = usePlayback();
  if (picks.length === 0) return null;
  return (
    <MediaRow title={strings.streaming.home.continuing}>
      {picks.map((p) => (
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
  );
}

/**
 * A row of titles, each opening its page; nothing without any. `row` is the row's own name on its page: a title may
 * be in several rows, and the focus returns to the one it was opened from (and to its "See all").
 */
export function TilesRow({ row, title, titles, history, onOpen, onSeeAll }: {
  row: string;
  title: string;
  titles: ({ film: LibVideo; series?: undefined } | { series: LibSeries; film?: undefined })[];
  history: History;
  onOpen: OpenTitle;
  onSeeAll?: (from: string) => void;
}) {
  if (titles.length === 0) return null;
  return (
    <MediaRow title={title} data-row-id={row} onSeeAll={onSeeAll && (() => onSeeAll(`row:${row}`))}>
      {titles.slice(0, ROW_MAX).map(({ film, series }) => {
        const id = `${row}:${(film ?? series).id}`;
        return film ? (
          <VideoTile key={id} video={film} history={history} id={id} quick onClick={() => onOpen({ kind: 'video', id: film.id }, id)} />
        ) : (
          <SeriesTile key={id} series={series} history={history} id={id} quick onClick={() => onOpen({ kind: 'series', id: series.id }, id)} />
        );
      })}
    </MediaRow>
  );
}
export const ofFilms = (films: LibVideo[]) => films.map((film) => ({ film }));
export const ofSeries = (all: LibSeries[]) => all.map((series) => ({ series }));

/** The sagas, each opening its page; nothing without any. */
export function SagasRow({ sagas, onSaga }: { sagas: Saga[]; onSaga: (id: number, tileId: string) => void }) {
  if (sagas.length === 0) return null;
  return (
    <MediaRow title={strings.sagas.row}>
      {sagas.map((c) => (
        <SagaTile key={c.id} saga={c} onOpen={() => onSaga(c.id, `saga:${c.id}`)} />
      ))}
    </MediaRow>
  );
}

/** What was saved of these titles, the latest first. */
export function useSavedTitles(shelves: Shelves) {
  const saved = useSaved();
  return useMemo(() => savedTitles([...saved.values()], shelves.films, shelves.series).slice(0, ROW_MAX), [saved, shelves]);
}

/** A row for each collection the person pinned, with what it holds of these titles; "See all" opens its page. */
export function PinnedRows({ shelves, history, onOpen, onCollection }: { shelves: Shelves; history: History; onOpen: OpenTitle; onCollection: (id: number, from: string) => void }) {
  const org = useOrganise();
  const pinned = useMemo(() => org.collections.filter((c: Collection) => c.pinned).map((c) => ({ collection: c, titles: titlesWith(org, shelves, { collection: c.id }) })), [org, shelves]);
  return (
    <>
      {pinned.map(({ collection, titles }) => (
        <TilesRow
          key={collection.id}
          row={`collection-${collection.id}`}
          title={collection.name}
          titles={[...ofFilms(titles.films), ...ofSeries(titles.series), ...ofFilms(titles.clips), ...ofFilms(titles.verticals)]}
          history={history}
          onOpen={onOpen}
          onSeeAll={(from) => onCollection(collection.id, from)}
        />
      ))}
    </>
  );
}
