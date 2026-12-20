import { strings } from '../../strings';
import type { Job } from './api';

const folderName = (path: string) => path.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || path;

/** A job's title: "Adding Films", "Adding 3 files", "Checking Music". */
export function jobTitle(job: Job): string {
  if (job.kind === 'rescan') return strings.queue.checking(job.place ? folderName(job.place) : strings.queue.allFolders);
  return strings.queue.adding(job.place ? folderName(job.place) : strings.queue.files(job.total));
}

/** How a finished job went. */
export function jobResult(job: Job): string {
  if (job.state === 'cancelled') return strings.queue.stopped(job.done, job.total);
  if (job.state === 'failed') return strings.queue.failed;
  return strings.queue.result(job.added, job.updated, job.missing, job.errors.length);
}
