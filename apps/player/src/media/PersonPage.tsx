import { useEffect, useState, type ButtonHTMLAttributes } from 'react';
import { IconButton, IconExternal, IconFileVideo, IconMonitor, IconUser, MediaRow, TextButton, TitleHeader, TitleTile } from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { blockedInBigPicture } from '../shell/bigPicture';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { PageNav } from './PageNav';
import type { Play } from './history';
import { usePoster, type LibSeries, type LibVideo } from './library';
import { personAbout, personInfo, posterOf, type About, type Known, type PersonInfo } from './online';
import { SeriesGrid, VideoGrid } from './VideoPages';
import { hasFile } from './parts';
import { openKnownPage } from './privacy';

type History = ReadonlyMap<string, Play>;

/** Who a page is about, as the title it was opened from names them. */
export interface PersonRef {
  id: number;
  name: string;
  face?: string | null;
}

const day = (date: string) => {
  const d = new Date(`${date}T12:00:00`);
  return Number.isNaN(d.getTime()) ? date : d.toLocaleDateString(undefined, { dateStyle: 'long' });
};

/** How old someone is, or was. */
function ageOf(born: string, died: string | null): number | null {
  const [a, b] = [new Date(born), died ? new Date(died) : new Date()];
  if (Number.isNaN(a.getTime()) || Number.isNaN(b.getTime())) return null;
  const before = b.getMonth() < a.getMonth() || (b.getMonth() === a.getMonth() && b.getDate() < a.getDate());
  return b.getFullYear() - a.getFullYear() - (before ? 1 : 0);
}

/** One line of facts: what they do, when and where they were born, when they died. */
function factsOf(about: About): string[] {
  const age = about.born ? ageOf(about.born, about.died) : null;
  return [
    about.department ? (strings.person.departments[about.department] ?? about.department) : '',
    about.born ? strings.person.born(day(about.born), about.died ? null : age) : '',
    about.birthplace ?? '',
    about.died ? strings.person.died(day(about.died), age) : '',
  ].filter(Boolean);
}

/**
 * A title someone is known for: one of the library's opens; another opens its page on the web (IMDb, or TMDB's own
 * when IMDb has none), by the tile itself and by a button that shows over its picture with the pointer or the focus.
 * A hidden title is one the library does not have, so it gets that page like any other.
 */
function KnownTile({ known, onOpen, ...rest }: { known: Known; onOpen?: () => void } & Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'title'>) {
  const notify = useNotify();
  const [poster, setPoster] = useState<string>();
  // Its page opens in the computer's browser: in Big Picture that would be under the window, and a note says so.
  const onWeb = !onOpen && isDesktop() ? () => void (blockedInBigPicture() || openKnownPage(known.kind, known.id).catch((e) => notify(strings.privacy.pageFailed(String(e)), 'error'))) : undefined;
  useEffect(() => {
    let alive = true;
    void posterOf(known.posterPath).then((p) => alive && setPoster(p));
    return () => {
      alive = false;
    };
  }, [known.posterPath]);
  return (
    <TitleTile
      shape="poster"
      title={known.title}
      subtitle={[known.year ? String(known.year) : '', onOpen ? strings.person.here : ''].filter(Boolean).join(' · ') || undefined}
      image={poster}
      icon={known.kind === 'movie' ? <IconFileVideo size={32} /> : <IconMonitor size={32} />}
      aria-disabled={onOpen || onWeb ? undefined : true}
      className={onOpen ? undefined : onWeb ? 'mp-known-away mp-known-web' : 'mp-known-away'}
      action={
        onWeb ? (
          <IconButton surface="overlay" label={strings.privacy.seeOnImdbFor(known.title)} onClick={onWeb}>
            <IconExternal size={20} />
          </IconButton>
        ) : undefined
      }
      onClick={onOpen ?? onWeb}
      {...rest}
    />
  );
}

/** How much of a long text shows before More: about what two columns hold beside the face on a wide page. */
const SHORT = 720;

/** From here on a text is set in two columns where the page is wide: a shorter one would be two stubs. */
const COLUMNS = 480;

/** The start of a long text, cut at a word's end. */
const shortOf = (text: string) => `${text.slice(0, SHORT).replace(/\s+\S*$/, '')}…`;

/**
 * Someone's page: their face, a few words about them, what they are known for, and the titles of the library they
 * are in. What TMDB says is asked when the page opens; what is in the library is there at once.
 */
export function PersonPage({ person, films, series, history, onOpenFilm, onOpenSeries, onBack, backLabel }: {
  person: PersonRef;
  films: LibVideo[];
  series: LibSeries[];
  history: History;
  onOpenFilm: (video: LibVideo) => void;
  onOpenSeries: (series: LibSeries) => void;
  onBack: () => void;
  backLabel: string;
}) {
  const [info, setInfo] = useState<PersonInfo | null>(null);
  const [about, setAbout] = useState<About | null>(null);
  const [whole, setWhole] = useState(false);
  useEffect(() => {
    let alive = true;
    void personInfo(person.id).then((i) => alive && setInfo(i), () => {});
    void personAbout(person.id).then((a) => alive && setAbout(a), () => {});
    return () => {
      alive = false;
    };
  }, [person.id]);
  const kept = usePoster(info?.face ?? person.face, 'full');
  // Someone found by a search may have no face yet: TMDB's small one meanwhile.
  const [fetched, setFetched] = useState<string>();
  const photo = kept ? null : (about?.photo ?? null);
  useEffect(() => {
    let alive = true;
    void posterOf(photo).then((p) => alive && setFetched(p));
    return () => {
      alive = false;
    };
  }, [photo]);
  const face = kept ?? fetched;
  const filmOf = (id: string) => films.find((f) => f.id === id || hasFile(f, { id }));
  const seriesOf = (key: string) => series.find((s) => s.key === key);
  const inFilms = [...new Set((info?.films ?? []).map(filmOf).filter((f): f is LibVideo => !!f))];
  const inSeries = (info?.series ?? []).map(seriesOf).filter((s): s is LibSeries => !!s);
  const openKnown = (k: Known) => {
    const film = k.owned && k.kind === 'movie' ? filmOf(k.owned) : undefined;
    const show = k.owned && k.kind === 'tv' ? seriesOf(k.owned) : undefined;
    return film ? () => onOpenFilm(film) : show ? () => onOpenSeries(show) : undefined;
  };
  const long = (about?.biography?.length ?? 0) > SHORT;
  const shown = about?.biography ? (long && !whole ? shortOf(about.biography) : about.biography) : undefined;
  return (
    <div className="mp-page">
      <PageNav backLabel={backLabel} onBack={onBack} />
      <TitleHeader
        title={person.name}
        facts={about ? factsOf(about) : undefined}
        summary={shown}
        summaryColumns={(shown?.length ?? 0) > COLUMNS}
        poster={face ?? undefined}
        posterShape="round"
        icon={<IconUser size={48} />}
      >
        {long ? <TextButton onClick={() => setWhole(!whole)}>{whole ? strings.person.less : strings.person.more}</TextButton> : undefined}
      </TitleHeader>
      {about && about.known.length > 0 ? (
        <MediaRow title={strings.person.known} headingLevel={3}>
          {about.known.map((k) => (
            <KnownTile key={`${k.kind}${k.id}`} known={k} onOpen={openKnown(k)} />
          ))}
        </MediaRow>
      ) : undefined}
      {info ? <h3 className="mp-heading-sm">{strings.videos.inLibrary(inFilms.length + inSeries.length)}</h3> : undefined}
      {inFilms.length > 0 ? <VideoGrid videos={inFilms} history={history} label={strings.streaming.kinds.film} onOpen={onOpenFilm} /> : undefined}
      {inSeries.length > 0 ? <SeriesGrid series={inSeries} history={history} label={strings.streaming.kinds.series} onOpen={onOpenSeries} /> : undefined}
    </div>
  );
}
