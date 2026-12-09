/**
 * The words of the "Project status" page, a page of the test build only (shell/pages.tsx). They live here rather than
 * in strings.ts so a release bundle carries none of them.
 */
export const statusStrings = {
  page: 'Project status',
  viewsLabel: 'Project status views',
  views: { board: 'Status', road: 'Roadmap', gantt: 'Timeline', docs: 'Docs' },
  refresh: 'Read again from disk',
  updated: (date: string) => `Updated ${date}`,
  loading: 'Reading the notes…',
  browserOnly: 'The project’s notes are read by the desktop test build, or by the windowless build with the bridge.',
  noStatusTitle: 'No status.json yet',
  noStatus: (folder: string) => `Put a status.json in ${folder} and refresh.`,
  noFolderTitle: 'No notes folder',
  noFolder: (folder: string) => `The notes are read from ${folder} (or PASTEL_DOCS_DIR). It isn’t there.`,
  failed: (why: string) => `The notes could not be read: ${why}`,
  board: {
    chips: 'At a glance',
    state: 'Where things stand',
    next: 'Next',
    you: 'Waiting for you',
    prs: 'Pull requests',
    prColumns: { repo: 'Repository', number: 'PR', title: 'Title', state: 'State', note: 'Note' },
    tones: { merged: 'Merged', review: 'In review', open: 'Open', done: 'Done', plan: 'Planned' } as Record<string, string>,
  },
  road: { now: 'Now', next: 'Next', later: 'Later' },
  gantt: {
    label: 'Timeline of the rounds',
    today: 'Today',
    lane: 'Lane',
    states: { done: 'Done', review: 'In review', plan: 'Planned' } as Record<string, string>,
    bar: (name: string, state: string, from: string, to: string) => `${name}: ${state}, ${from} to ${to}`,
    empty: 'status.json has no lanes or tasks.',
  },
  docs: {
    index: 'Notes',
    search: 'Search all notes',
    noMatches: 'No note has these words.',
    matches: (count: number) => (count === 1 ? '1 match' : `${count} matches`),
    hit: (at: number, of: number) => `${at} of ${of}`,
    previous: 'Previous match',
    next: 'Next match',
    pick: 'Pick a note on the left.',
    missing: (name: string) => `${name} isn’t there any more.`,
    groups: { top: 'Notes', archives: 'Archives', other: 'Other' },
    modified: (date: string, size: string) => `${date} · ${size}`,
  },
};
