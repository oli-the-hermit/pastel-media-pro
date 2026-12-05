import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { IconButton, IconChecklist, IconChevronDown, Menu, SelectionBar, TextButton, useSelection, type MenuItem, type Selection } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { markPlays } from './history';
import type { OrgTitle } from './organise';
import { useOrganiseDialogs } from './OrganiseDialogs';
import { copyPaths } from './parts';
import { filmSaved, isSaved, seriesKey, setSaved, useSaved } from './saved';
import { addToWatchlist, itemOfFilm, itemOfSeries, useWatchlists } from './watchlists';
import { useWatchlistDialogs } from './WatchlistActions';

/** How a title is told apart while several are chosen: a film or a clip by its id, a series by its key. */
export const selectId = (t: OrgTitle) => (t.series ? `series:${seriesKey(t.series)}` : t.video.id);

/** Choosing several of the titles a page lists, to act on them together (ux.md §6). */
export interface Selecting {
  /** Whether tiles are being ticked now: a click on one then ticks it. */
  on: boolean;
  start: () => void;
  stop: () => void;
  has: (title: OrgTitle) => boolean;
  /** A click on a tile, with Shift for a range. */
  toggle: (title: OrgTitle, range: boolean) => void;
  /** The titles ticked, in the order they are listed. */
  titles: OrgTitle[];
  selection: Selection;
}

/**
 * The selection of a page's titles, as they are listed. While it is on, Esc leaves it and Ctrl+A ticks everything
 * listed (not while typing, nor in a dialog or a menu).
 */
export function useSelecting(listed: readonly OrgTitle[]): Selecting {
  const [on, setOn] = useState(false);
  const ids = useMemo(() => listed.map(selectId), [listed]);
  const selection = useSelection(ids);
  const { clear, all } = selection;
  const stop = () => {
    clear();
    setOn(false);
  };

  useEffect(() => {
    if (!on) return;
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null;
      if (e.defaultPrevented || el?.closest('input, textarea, select, [contenteditable="true"], [role="dialog"], [role="menu"], [role="listbox"]')) return;
      if (e.key === 'Escape') {
        // Used here: the page under this one stays (Esc is also Back, `shell/pageKeys.ts`).
        e.preventDefault();
        clear();
        setOn(false);
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') {
        e.preventDefault();
        all();
      }
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [on, clear, all]);

  const titles = useMemo(() => {
    const picked = new Set(selection.selected);
    return listed.filter((t) => picked.has(selectId(t)));
  }, [listed, selection.selected]);

  return { on, start: () => setOn(true), stop, has: (t) => selection.has(selectId(t)), toggle: (t, range) => selection.toggle(selectId(t), range), titles, selection };
}

/** Starts and stops selecting: a bare icon among what acts on the library, pressed while it is on. */
export function SelectButton({ selecting }: { selecting: Selecting }) {
  return (
    <IconButton label={selecting.on ? strings.organise.stopSelecting : strings.organise.select} surface={0} aria-pressed={selecting.on} onClick={selecting.on ? selecting.stop : selecting.start}>
      <IconChecklist size={18} />
    </IconButton>
  );
}

/**
 * The bar of a selection: how many titles are ticked, and what can be done with them all. Labels and collections open
 * their pickers, which stay open over the selection; the rest act at once and say what they did.
 */
export function SelectionActions({ selecting, more }: { selecting: Selecting; /** One more action, of the shelf the selection is on, after the others. */ more?: ReactNode }) {
  const notify = useNotify();
  const dialogs = useOrganiseDialogs();
  const watchlistDialogs = useWatchlistDialogs();
  const lists = useWatchlists();
  const saved = useSaved();
  if (!selecting.on) return null;

  const { titles } = selecting;
  const none = titles.length === 0;
  const failed = (e: unknown) => notify(strings.playlists.failed(String(e)), 'error');
  const itemOf = (t: OrgTitle) => (t.series ? itemOfSeries(t.series) : itemOfFilm(t.video));
  const each = async (work: (t: OrgTitle) => Promise<unknown>) => {
    for (const t of titles) await work(t);
  };

  const save = () =>
    void each((t) => {
      if (t.series) return isSaved(saved, 'series', seriesKey(t.series)) ? Promise.resolve() : setSaved('series', seriesKey(t.series), true);
      return filmSaved(saved, t.video) ? Promise.resolve() : setSaved('film', t.video.id, true);
    }).then(() => notify(strings.organise.saved(titles.length), 'success'), failed);
  const watched = () =>
    void markPlays(titles.flatMap((t) => (t.series ? t.series.episodes.flatMap(copyPaths) : copyPaths(t.video))), true).then(() => notify(strings.organise.watched(titles.length), 'success'), failed);
  const toList: MenuItem[] = [
    { key: 'new', label: strings.watchlists.newMenu, onSelect: () => watchlistDialogs.create() },
    ...(lists.length > 0 ? [{ key: 'divider', divider: true as const }] : []),
    ...lists.map((w) => ({
      key: `watchlist-${w.id}`,
      label: w.name,
      onSelect: () => void each((t) => addToWatchlist(w.id, itemOf(t))).then(() => notify(strings.organise.addedTo(titles.length, w.name), 'success'), failed),
    })),
  ];

  return (
    <SelectionBar label={strings.organise.selected(titles.length)} onClear={selecting.stop}>
      <TextButton disabled={none} onClick={() => dialogs.labels(titles)}>
        {strings.organise.labels}
      </TextButton>
      <TextButton disabled={none} onClick={() => dialogs.collections(titles)}>
        {strings.organise.collectionsMenu}
      </TextButton>
      {none ? (
        <TextButton disabled>{strings.organise.watchlist}</TextButton>
      ) : (
        <Menu
          align="end"
          ariaLabel={strings.organise.watchlist}
          triggerClassName="mp-sort mp-bar-menu"
          trigger={
            <>
              {strings.organise.watchlist}
              <IconChevronDown size={16} />
            </>
          }
          items={toList}
        />
      )}
      <TextButton disabled={none} onClick={save}>
        {strings.organise.save}
      </TextButton>
      <TextButton disabled={none} onClick={watched}>
        {strings.organise.markWatched}
      </TextButton>
      {more}
    </SelectionBar>
  );
}
