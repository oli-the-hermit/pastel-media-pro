import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Button, EmptyState, IconBell, IconButton, IconCheck, IconFileVideo, IconFolder, IconMusic, IconUser, IconWarning, ListRow, TextButton, TransferRow } from '@pastel-studio/react';
import { clearFinished, dismissJob, isOver, retryJob, stopJob, useJobs, type Job } from '../media/import/api';
import { jobResult, jobTitle } from '../media/import/jobWords';
import type { Library } from '../media/library';
import { usePlaces } from '../media/LibraryFolders';
import { LookDialog } from '../media/LookDialog';
import { refreshOnline, useOnline } from '../media/online';
import { useSettings } from '../settings';
import { strings } from '../strings';
import { useNotify } from './notify';
import { PanelButton } from './PanelButton';

const words = strings.notifications;
const LABELS = { transferCounting: strings.queue.finding };

/** A job that did not do all it should: it waits for Retry, or to be put away. */
const wentWrong = (j: Job) => j.state === 'failed' || (isOver(j) && j.errors.length > 0);

/** A job says when it starts and how it ended in a short note: nothing else shows it while the panel is closed. */
function useJobNotes(jobs: Job[], quiet: boolean) {
  const notify = useNotify();
  const over = useRef<Map<number, boolean> | null>(null);
  useEffect(() => {
    const was = over.current;
    over.current = new Map(jobs.map((j) => [j.id, isOver(j)]));
    if (!was || quiet) return;
    for (const j of jobs) {
      const before = was.get(j.id);
      if (before === undefined && !isOver(j)) notify(words.started(jobTitle(j)), 'info');
      else if (before === false && isOver(j) && j.state !== 'cancelled') notify(words.ended(jobTitle(j), jobResult(j)), wentWrong(j) ? 'error' : 'success');
    }
  }, [jobs, quiet, notify]);
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mp-notes" aria-label={title}>
      <h3 className="mp-panel-label">{title}</h3>
      {children}
    </section>
  );
}

/**
 * The notification center (ux.md §6, 2026-12-20): a bell in the top bar with how many things are open. Its panel has
 * the library's work under way (the import queue), what waits for the person (titles, albums and artists whose match is
 * not sure, files that can't be found, work that failed), and the work that is done. The number counts the first two.
 * Nothing of the library is asked for until a page has read it: never at launch (D16).
 */
export function Notifications({ library, onReviewFiles, quiet = false }: {
  library: Library | null;
  /** Opens where the folders are (Settings → Library). Not in Big Picture, which has no Settings. */
  onReviewFiles?: () => void;
  /** A film plays: no notes over it. */
  quiet?: boolean;
}) {
  const jobs = useJobs();
  const online = useOnline(false);
  const { showStreaming } = useSettings();
  const [places, readPlaces] = usePlaces(library !== null, library);
  const [look, setLook] = useState<'titles' | 'albums' | 'artists' | null>(null);
  useJobNotes(jobs, quiet);
  // What wants a look changes with the library.
  useEffect(() => {
    if (library) void refreshOnline();
  }, [library]);

  const going = jobs.filter((j) => !isOver(j));
  const wrong = jobs.filter(wentWrong);
  const done = jobs.filter((j) => isOver(j) && !wentWrong(j));
  const titles = online?.tmdbKey && showStreaming ? online.look : 0;
  const albums = online?.music?.on ? online.music.look : 0;
  const artists = online?.music?.on ? (online.music.artistLook ?? 0) : 0;
  const lost = places.filter((p) => !p.found).length;
  const missing = places.reduce((n, p) => n + (p.found ? p.missing : 0), 0);
  const asks = [titles, albums, artists, missing, lost].filter((n) => n > 0).length + wrong.length;
  const open = going.length + asks;

  const row = (job: Job) => (
    <TransferRow
      key={job.id}
      title={jobTitle(job)}
      state={job.state}
      current={job.current ?? undefined}
      doneBytes={job.doneBytes}
      totalBytes={job.totalBytes}
      result={isOver(job) ? jobResult(job) : undefined}
      errors={job.errors}
      onStop={() => void stopJob(job.id)}
      onRetry={() => void retryJob(job.id)}
      onDismiss={() => void dismissJob(job.id)}
      labels={LABELS}
    />
  );
  const ask = (icon: ReactNode, title: string, hint: string, onReview: (() => void) | undefined) => (
    <ListRow
      as="div"
      role="listitem"
      icon={icon}
      title={title}
      description={hint}
      actions={
        onReview && (
          <Button size="sm" aria-label={`${words.review}: ${title}`} onClick={onReview}>
            {words.review}
          </Button>
        )
      }
    />
  );

  return (
    <>
      <PanelButton
        label={words.title}
        className="mp-notes-panel"
        onOpenChange={(shown) => shown && library && readPlaces()}
        button={(props) => (
          <IconButton label={words.open(open)} badge={open} {...props}>
            <IconBell size={19} />
          </IconButton>
        )}
      >
        {(close) => {
          const then = (act: () => void) => () => {
            close();
            act();
          };
          const files = onReviewFiles && then(onReviewFiles);
          return (
            <>
              <header className="mp-panel-head">
                <h2>{words.title}</h2>
                {done.length > 0 ? <TextButton onClick={() => void clearFinished()}>{words.clearFinished}</TextButton> : undefined}
              </header>
              {open + done.length === 0 ? <EmptyState size="sm" icon={<IconCheck />} title={words.none} /> : undefined}
              {going.length > 0 ? <Group title={words.going}>{going.map(row)}</Group> : undefined}
              {asks > 0 ? (
                <Group title={words.waiting}>
                  {titles + albums + artists + missing + lost > 0 ? (
                    <div role="list" className="mp-rows" aria-label={words.waiting}>
                      {titles > 0 ? ask(<IconFileVideo size={18} />, strings.look.open(titles), words.lookHint, then(() => setLook('titles'))) : undefined}
                      {albums > 0 ? ask(<IconMusic size={18} />, strings.album.look.open(albums), words.lookHint, then(() => setLook('albums'))) : undefined}
                      {artists > 0 ? ask(<IconUser size={18} />, strings.artist.look.open(artists), words.lookHint, then(() => setLook('artists'))) : undefined}
                      {lost > 0 ? ask(<IconFolder size={18} />, words.folders(lost), words.missingHint, files) : undefined}
                      {missing > 0 ? ask(<IconWarning size={18} />, words.missing(missing), words.missingHint, files) : undefined}
                    </div>
                  ) : undefined}
                  {wrong.map(row)}
                </Group>
              ) : undefined}
              {done.length > 0 ? <Group title={words.finished}>{done.map(row)}</Group> : undefined}
            </>
          );
        }}
      </PanelButton>
      <LookDialog
        open={look !== null}
        kind={look ?? 'titles'}
        onClose={() => {
          setLook(null);
          void refreshOnline();
        }}
      />
    </>
  );
}
