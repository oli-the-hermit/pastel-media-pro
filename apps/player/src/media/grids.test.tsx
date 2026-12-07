import { render } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Play } from './history';
import type { LibSeries, LibTrack, LibVideo, Library } from './library';
import { buildMusic } from './music';
import { AlbumsGrid } from './MusicPage';
import { keepSame } from './steady';
import { SeriesGrid, VideoGrid } from './VideoPages';

// Every tile asks for its picture each time it is drawn: what is asked for is what was drawn.
const drawn = vi.hoisted(() => [] as string[]);
vi.mock('./library', async (original) => ({
  ...(await original<typeof import('./library')>()),
  usePoster: (hash: string | null | undefined) => {
    drawn.push(hash ?? '');
    return undefined;
  },
  useCover: (albumId: string) => {
    drawn.push(albumId);
    return undefined;
  },
}));
vi.mock('./playback', async (original) => ({ ...(await original<typeof import('./playback')>()), usePlayback: () => ({ video: null, current: null }) }));

const video = (id: string, more: Partial<LibVideo> = {}): LibVideo => ({
  id,
  title: `Film ${id}`,
  year: 1990,
  season: null,
  episode: null,
  episodeTitle: null,
  fileName: `${id}.mkv`,
  path: `D:/Videos/${id}.mkv`,
  poster: `poster-${id}`,
  genres: ['Drama'],
  ...more,
});
const play = (path: string): Play => ({ path, position: 600, duration: 6000, finished: false, count: 1, lastPlayedAt: 5 });
/** The library as it comes over again: equal, and not one object of it the same. */
const readAgain = <T,>(what: T): T => JSON.parse(JSON.stringify(what)) as T;
const none: ReadonlyMap<string, Play> = new Map();

beforeEach(() => {
  drawn.length = 0;
});

describe('A grid of 1,500 films', () => {
  const films = Array.from({ length: 1500 }, (_, i) => video(`f${i}`));

  it('draws nothing again when the library is read again and is as it was', () => {
    const { rerender } = render(<VideoGrid videos={films} history={none} label="Films" onOpen={() => {}} />);
    expect(drawn).toHaveLength(1500);
    drawn.length = 0;
    rerender(<VideoGrid videos={keepSame(films, readAgain(films))} history={none} label="Films" onOpen={() => {}} />);
    expect(drawn).toEqual([]);
  });

  it('draws one tile again when one title changed, and still opens the right one', () => {
    const opened: string[] = [];
    const { rerender, container } = render(<VideoGrid videos={films} history={none} label="Films" onOpen={() => {}} />);
    drawn.length = 0;
    const after = readAgain(films);
    after[700] = { ...after[700], poster: 'a-new-poster' };
    rerender(<VideoGrid videos={keepSame(films, after)} history={none} label="Films" onOpen={(v) => opened.push(v.id)} />);
    expect(drawn).toEqual(['a-new-poster']);
    // A tile that was not drawn again calls what the page gives now.
    container.querySelector<HTMLElement>('[data-tile-id="f3"]')!.click();
    expect(opened).toEqual(['f3']);
  });

  it('draws one tile again when one film was watched', () => {
    const { rerender } = render(<VideoGrid videos={films} history={none} label="Films" onOpen={() => {}} />);
    drawn.length = 0;
    rerender(<VideoGrid videos={films} history={new Map([[films[42].path, play(films[42].path)]])} label="Films" onOpen={() => {}} />);
    expect(drawn).toEqual(['poster-f42']);
  });

  it('follows a film in two files by either of them', () => {
    const parts = [1, 2].map((n) => ({ id: `p${n}`, path: `D:/Videos/two CD${n}.avi`, fileName: `two CD${n}.avi`, duration: 4000, size: 1, missing: false }));
    const some = [video('one'), video('two', { path: parts[0].path, parts })];
    const { rerender } = render(<VideoGrid videos={some} history={none} label="Films" onOpen={() => {}} />);
    drawn.length = 0;
    rerender(<VideoGrid videos={some} history={new Map([[parts[1].path, play(parts[1].path)]])} label="Films" onOpen={() => {}} />);
    expect(drawn).toEqual(['poster-two']);
  });
});

describe('A grid of series', () => {
  it('draws again only the series an episode of which was watched', () => {
    const series: LibSeries[] = Array.from({ length: 40 }, (_, s) => ({
      id: `s${s}`,
      title: `Series ${s}`,
      poster: `poster-s${s}`,
      episodes: Array.from({ length: 10 }, (_, e) => video(`s${s}e${e}`, { season: 1, episode: e + 1 })),
    }));
    const { rerender } = render(<SeriesGrid series={series} history={none} label="Series" onOpen={() => {}} />);
    expect(drawn).toHaveLength(40);
    drawn.length = 0;
    const seen = series[7].episodes[4].path;
    rerender(<SeriesGrid series={keepSame(series, readAgain(series))} history={new Map([[seen, play(seen)]])} label="Series" onOpen={() => {}} />);
    expect(drawn).toEqual(['poster-s7']);
  });
});

describe('A grid of albums', () => {
  const track = (id: string, album: string): LibTrack => ({ id, title: `Song ${id}`, artist: 'Someone', album, number: 1, disc: null, year: 2000, duration: 200, path: `D:/Music/${id}.flac`, unplayable: false });
  const music = (n: number): Pick<Library, 'tracks' | 'albums'> => ({
    tracks: Array.from({ length: n }, (_, i) => track(`t${i}`, `Album ${i}`)),
    albums: Array.from({ length: n }, (_, i) => ({ id: `a${i}`, title: `Album ${i}`, artist: 'Someone', year: 2000, trackIds: [`t${i}`] })),
  });

  it('draws nothing again for the same albums built again, and one for an album that changed', () => {
    const before = music(300);
    const { rerender } = render(<AlbumsGrid albums={buildMusic(before).albums} onOpen={() => {}} />);
    expect(drawn).toHaveLength(300);
    drawn.length = 0;
    rerender(<AlbumsGrid albums={buildMusic(keepSame(before, readAgain(before))).albums} onOpen={() => {}} />);
    expect(drawn).toEqual([]);
    const after = readAgain(before);
    after.albums[9] = { ...after.albums[9], title: 'Another name' };
    rerender(<AlbumsGrid albums={buildMusic(keepSame(before, after)).albums} onOpen={() => {}} />);
    expect(drawn).toEqual(['a9']);
  });
});
