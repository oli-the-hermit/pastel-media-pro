import { useEffect, useState } from 'react';
import { FactList, Modal, ModalForm, SegmentedControl, formatBytes, formatTime } from '@pastel-studio/react';
import { strings } from '../strings';
import { Failed, Reading } from './States';
import { videoDetails, type Details, type Stream } from './corrections';
import type { LibVideo } from './library';
import { partsOf } from './parts';
import { languageName } from './watching';

const day = (seconds: number) => (seconds > 0 ? new Date(seconds * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' }) : '');

function streamText(s: Stream): string {
  // A stream is often titled with what it is ("Mono", "English"): not said twice.
  const said = [s.language ? languageName(s.language) : '', s.codec?.toUpperCase() ?? '', s.channels ?? ''].filter(Boolean);
  const title = s.title && !said.some((x) => x.toLowerCase() === s.title?.toLowerCase()) ? s.title : '';
  return [...said, title, s.external ? strings.details.external : ''].filter(Boolean).join(' · ');
}

/** What a file is, as name and value; what is not known is left out. */
function factsOf(d: Details): [string, string[]][] {
  const video = d.streams.find((s) => s.kind === 'video');
  const of = (kind: string) => d.streams.filter((s) => s.kind === kind).map(streamText).filter(Boolean);
  const all: [string, string[]][] = [
    [strings.details.file, [d.fileName]],
    [strings.details.folder, [d.folder]],
    [strings.details.size, [d.size > 0 ? formatBytes(d.size) : '']],
    [strings.details.length, [d.duration ? formatTime(d.duration) : '']],
    [
      strings.details.picture,
      [[d.width && d.height ? `${d.width} × ${d.height}` : '', video?.codec?.toUpperCase() ?? '', d.hdr ?? '', d.fps ? strings.details.fps(Math.round(d.fps * 1000) / 1000) : ''].filter(Boolean).join(' · ')],
    ],
    [strings.details.audio, of('audio')],
    [strings.details.subtitles, of('sub')],
    [strings.details.chapters, [d.chapters > 0 ? String(d.chapters) : '']],
    [strings.details.container, [d.container ?? '']],
    [strings.details.added, [day(d.addedAt)]],
    [strings.details.changed, [day(d.changedAt)]],
  ];
  return all.map(([name, values]): [string, string[]] => [name, values.filter(Boolean)]).filter(([, values]) => values.length > 0);
}

/**
 * A video's file: its name, where it is and what is in it. A film in several files has one of these for each part,
 * chosen at the top. It only shows: the File info tab of Edit details, and a tile's dialog of that name.
 */
export function FileInfo({ video }: { video: LibVideo }) {
  const [details, setDetails] = useState<Details | 'failed' | null>(null);
  /** Counts the Try agains: each reads the file once more. */
  const [tries, setTries] = useState(0);
  const parts = partsOf(video);
  const [part, setPart] = useState(0);
  const opened = video.path;
  const playing = video.part?.index ?? 0;
  // Opened anew: the part that plays, or the first.
  useEffect(() => setPart(playing), [opened, playing]);
  const path = parts ? (parts[part] ?? parts[0]).path : video.path;
  useEffect(() => {
    setDetails(null);
    if (!path) return;
    let alive = true;
    void videoDetails(path).then((d) => alive && setDetails(d), () => alive && setDetails('failed'));
    return () => {
      alive = false;
    };
  }, [path, tries]);
  return (
    <ModalForm as="div">
      {parts ? (
        <SegmentedControl
          options={parts.map((_, i) => ({ value: String(i), label: strings.versions.part(i + 1) }))}
          value={String(part)}
          onChange={(v) => setPart(Number(v))}
          ariaLabel={strings.videos.parts(parts.length)}
          surface={1}
        />
      ) : undefined}
      {details === null ? (
        <Reading size="sm">{strings.details.reading}</Reading>
      ) : details === 'failed' ? (
        <Failed size="sm" onRetry={() => setTries((n) => n + 1)}>{strings.details.failed}</Failed>
      ) : (
        <FactList facts={factsOf(details).map(([label, value]) => ({ label, value }))} />
      )}
    </ModalForm>
  );
}

/** File info in a dialog of its own, where there is no Edit details to hold it (a tile's menu). */
export function DetailsDialog({ video, onClose }: { video: LibVideo | null; onClose: () => void }) {
  return (
    <Modal isOpen={video !== null} title={strings.details.title} description={video?.fileName} onClose={onClose} dismissible wide>
      {video ? <FileInfo key={video.path} video={video} /> : undefined}
    </Modal>
  );
}
