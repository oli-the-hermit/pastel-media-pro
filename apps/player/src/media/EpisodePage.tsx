import { useEffect, useMemo, useState } from 'react';
import { Button, IconCopy, IconEdit, IconFileImage, IconFileVideo, IconSearch, MediaRow, Select, formatTime, type MenuItem } from '@pastel-studio/react';
import { strings } from '../strings';
import { DetailsDialog } from './DetailsDialog';
import { EditDialog, type EditTarget } from './EditDialog';
import { markPlays, resumePoint, useHistory } from './history';
import { wantFrames, type LibSeries, type LibVideo } from './library';
import { useMissing } from './missing';
import { useEpisodeInfo, type Credit, type TitleInfo } from './online';
import { copyPaths, partsOf, playFor } from './parts';
import { PicturesDialog } from './PicturesDialog';
import { usePlayback } from './playback';
import { languagesOf } from './quality';
import { asVersion } from './streaming';
import { VersionsDialog } from './VersionsDialog';
import { CastCard, EpisodeTile, TitlePage, lengthOf, movieBadges, seasonName, seasonOf, useTrying, versionOption } from './VideoPages';
import { useWake } from './wake';
import { neighbour } from './watching';

/** A day as it is written out: "1 December 2017". */
const day = (date: string) => {
  const d = new Date(`${date}T12:00:00`);
  return Number.isNaN(d.getTime()) ? date : d.toLocaleDateString(undefined, { dateStyle: 'long' });
};

/** Who wrote an episode, whatever TMDB calls the job: the header has one line for writing. */
const WRITING = new Set(['Teleplay', 'Story']);

/**
 * An episode's own page (ux.md §6): its picture behind its number and name, when it aired, its length, score and
 * description, Play, the episodes before and after it, who is only in this one, and the rest of its season.
 * What is said about the file and what can be edited are in the same dock as on a film's page. An episode with
 * several files is one episode: which of them plays is chosen beside Play, as on a film's page.
 */
export function EpisodeTitle({ series, episode, onOpen, onPerson, onBack, onMarked }: {
  series: LibSeries;
  episode: LibVideo;
  /** Opens another episode of the series on this page. */
  onOpen: (episode: LibVideo) => void;
  onPerson?: (person: Credit) => void;
  /** Back to its series, on this episode's season. */
  onBack: () => void;
  /** It was marked as something else: it is not this series' episode any more. */
  onMarked?: () => void;
}) {
  const playback = usePlayback();
  const history = useHistory();
  const missing = useMissing();
  const trying = useTrying();
  const [details, setDetails] = useState(false);
  const [asked, setAsked] = useState<string | null>(null);
  const [filing, setFiling] = useState(false);
  const [editing, setEditing] = useState<EditTarget | null>(null);
  const [picturing, setPicturing] = useState<EditTarget | null>(null);
  const found = useEpisodeInfo(series.key ? episode.path : undefined, episode);
  // Who directed and wrote it, where a title's page says who made the title.
  const info = useMemo(
    (): TitleInfo | null =>
      found && found.crew.length > 0
        ? {
            tagline: null, certification: null, originalTitle: null, status: null, cast: [], studios: [], saga: null, inSaga: [], similar: [],
            logo: null, logoTone: null, backdrop: null, backdropOf: null, look: false, reasons: [],
            crew: found.crew.map((p) => (p.role && WRITING.has(p.role) ? { ...p, role: 'Writer' } : p)),
          }
        : null,
    [found],
  );
  // No picture of its own yet: one is made from the video, ahead of the rest of the library's.
  const { path, still, missing: gone } = episode;
  useEffect(() => {
    if (!still && !gone) wantFrames([path]);
  }, [path, still, gone]);

  const season = seasonOf(episode);
  const number = strings.videos.episodeNumber(episode.episode, episode.lastEpisode);
  const name = strings.videos.episodeRow(episode.episode, episode.episodeTitle, episode.lastEpisode);
  // The copy that plays: the one chosen here, or else the one watched last (before that, the best of them).
  const versions = episode.versions ?? [];
  const version = versions.find((v) => v.path === asked);
  const video = version ? asVersion(episode, version) : episode;
  const seen = playFor(video, history);
  const left = resumePoint(seen);
  const watched = seen?.finished ?? false;
  // The file to look for, of a copy in parts: the one that isn't there.
  const lost = partsOf(video)?.find((p) => p.missing) ?? video;
  // A disk that sleeps is woken while the page is read, not after Play (Round P).
  useWake(video.missing ? null : video.path);
  const [before, after] = [neighbour(series.episodes, episode, -1), neighbour(series.episodes, episode, 1)];
  const others = series.episodes.filter((e) => seasonOf(e) === season);
  // Edit details' second tab, Type, says what the file is and where it belongs.
  const target: EditTarget = { kind: 'episode', key: episode.path, name, file: { video: episode, series } };
  const picture: EditTarget = { kind: 'episode', key: episode.path, name };
  const gear: MenuItem[] = [
    { key: 'files', label: strings.versions.menu, icon: <IconCopy size={16} />, onSelect: () => setFiling(true) },
    { key: 'edit', label: strings.edit.details, icon: <IconEdit size={16} />, onSelect: () => setEditing(target) },
    { key: 'pictures', label: strings.pictures.menuOne, icon: <IconFileImage size={16} />, onSelect: () => setPicturing(picture) },
  ];
  return (
    <TitlePage
      kind={strings.videos.episodeOf(series.title || strings.videos.unknownSeries, found?.seasonName ?? seasonName(season), episode.episodeTitle ? number : '')}
      title={episode.episodeTitle || number}
      facts={[found?.airDate ? strings.videos.aired(day(found.airDate)) : '', lengthOf(video), episode.episodeTitle || episode.episode != null ? '' : video.fileName].filter(Boolean)}
      badges={movieBadges(video)}
      languages={{ audio: languagesOf(video.audio), subtitles: languagesOf(video.subtitles) }}
      keep={{ watched, onWatched: () => trying(markPlays(copyPaths(video), !watched)) }}
      onVersions={() => setFiling(true)}
      icon={<IconFileVideo size={48} />}
      backdrop={episode.still ?? episode.backdrop ?? series.backdrop}
      overview={episode.overview}
      rating={episode.rating ? { value: episode.rating, source: episode.ratingSource } : null}
      play={
        video.missing
          ? { label: strings.missing.find, icon: <IconSearch />, onClick: () => missing.find({ path: lost.path, name: lost.fileName }) }
          : { label: left > 0 ? strings.videos.resume(formatTime(left)) : strings.videos.play, onClick: () => playback.playVideo(video, { source: { series } }) }
      }
      also={
        <>
          {!video.missing && left > 0 ? (
            <Button size="lg" onClick={() => playback.playVideo(video, { source: { series }, fromStart: true })}>
              {strings.videos.startOver}
            </Button>
          ) : undefined}
          <Button size="lg" disabled={!before} onClick={() => before && onOpen(before)}>
            {strings.videos.previousEpisode}
          </Button>
          <Button size="lg" disabled={!after} onClick={() => after && onOpen(after)}>
            {strings.videos.nextEpisode}
          </Button>
          {versions.length > 1 ? (
            <div className="mp-version-pick">
              <Select value={video.path} onChange={setAsked} options={versions.map(versionOption)} ariaLabel={strings.videos.versions(versions.length)} />
            </div>
          ) : undefined}
        </>
      }
      note={video.missing ? strings.missing.short : undefined}
      info={info}
      onPerson={onPerson}
      onDetails={() => setDetails(true)}
      gear={gear}
      onBack={onBack}
      backLabel={series.title || strings.videos.unknownSeries}
    >
      <DetailsDialog video={details ? video : null} onClose={() => setDetails(false)} />
      <VersionsDialog film={filing ? episode : null} series={series} onClose={() => setFiling(false)} />
      <EditDialog target={editing} onClose={() => setEditing(null)} onMarked={onMarked} />
      <PicturesDialog target={picturing} onClose={() => setPicturing(null)} />
      {found && found.guests.length > 0 && onPerson ? (
        <MediaRow title={strings.videos.guests} headingLevel={3}>
          {found.guests.map((p) => (
            <CastCard key={`${p.id}-${p.role ?? ''}`} person={p} onOpen={onPerson} />
          ))}
        </MediaRow>
      ) : undefined}
      {others.length > 1 ? (
        <MediaRow title={strings.videos.moreOf(found?.seasonName ?? seasonName(season))} headingLevel={3}>
          {others.map((e) => (
            <EpisodeTile key={e.id} episode={e} history={history} current={e.id === episode.id} onOpen={() => onOpen(e)} />
          ))}
        </MediaRow>
      ) : undefined}
    </TitlePage>
  );
}
