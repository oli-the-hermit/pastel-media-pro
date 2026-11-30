import { useEffect, useState } from 'react';
import { Button, EmptyState, Modal, formatBytes, formatTime } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { standAlone, videoDetails, type Details, type Stream } from './corrections';
import type { LibVideo } from './library';

/** A language's name for its code ("jpn" → "Japanese"); the code when it isn't known. */
function languageName(code: string): string {
  try {
    return new Intl.DisplayNames(['en'], { type: 'language' }).of(code) ?? code;
  } catch {
    return code;
  }
}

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

/** A video's file: its name, where it is and what is in it. For one copy of a film, also "this is not a copy of it". */
export function DetailsDialog({ video, onClose }: { video: LibVideo | null; onClose: () => void }) {
  const notify = useNotify();
  const [details, setDetails] = useState<Details | 'failed' | null>(null);
  const path = video?.path;
  useEffect(() => {
    setDetails(null);
    if (!path) return;
    let alive = true;
    void videoDetails(path).then((d) => alive && setDetails(d), () => alive && setDetails('failed'));
    return () => {
      alive = false;
    };
  }, [path]);
  const apart = () => {
    if (!path) return;
    void standAlone(path).then(
      () => {
        notify(strings.details.apartDone, 'success');
        onClose();
      },
      (e) => notify(strings.match.failed(String(e)), 'error'),
    );
  };
  return (
    <Modal isOpen={video !== null} title={strings.details.title} onClose={onClose} dismissible wide>
      {video ? (
        <div className="mp-form">
          {details === null ? (
            <EmptyState size="sm">{strings.details.reading}</EmptyState>
          ) : details === 'failed' ? (
            <EmptyState size="sm">{strings.details.failed}</EmptyState>
          ) : (
            <dl className="mp-details">
              {factsOf(details).map(([name, values]) => (
                <div key={name}>
                  <dt>{name}</dt>
                  {values.map((v, i) => (
                    <dd key={i}>{v}</dd>
                  ))}
                </div>
              ))}
            </dl>
          )}
          <div className="mp-match-foot">
            {(video.versions?.length ?? 0) > 1 ? <Button onClick={apart}>{strings.details.apart}</Button> : <span />}
            <Button onClick={onClose}>{strings.details.close}</Button>
          </div>
        </div>
      ) : undefined}
    </Modal>
  );
}
