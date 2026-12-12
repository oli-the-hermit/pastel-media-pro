import { useMemo, useState, type ButtonHTMLAttributes } from 'react';
import { Card, CardHeader, Combobox, IconBookmark, IconButton, IconEdit, IconFileVideo, IconMonitor, IconTrash, ListRow, Menu, TitleTile, type ComboboxOption, type MenuItem } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { usePoster, usePosters } from './library';
import { firstFew, matcher } from './listing';
import { PageNav } from './PageNav';
import { Nothing } from './States';
import { genresOf, videoName, type Shelves } from './streaming';
import { addToWatchlist, itemOfFilm, itemOfSeries, setWatchItems, titlesOf, type Watchlist, type WatchTitle } from './watchlists';
import { useWatchlistDialogs } from './WatchlistActions';

/* A person's watchlists, on Streaming (moved from the Library on the user's word, 2026-12-09: "Move to Streaming"). */
/** A watchlist as a tile: its name, how many titles, and the posters of its first four. */
export function WatchlistTile({ list, shelves, onOpen, ...rest }: { list: Watchlist; shelves: Shelves; onOpen: () => void } & Pick<ButtonHTMLAttributes<HTMLButtonElement>, 'tabIndex'>) {
  const titles = useMemo(() => titlesOf(list.items, shelves.films, shelves.series), [list, shelves]);
  const posters = usePosters(titles.slice(0, 4).map((t) => (t.film ? (t.film.poster ?? t.film.backdrop) : (t.series.poster ?? t.series.backdrop))), 'tile');
  return (
    <TitleTile
      title={list.name}
      subtitle={strings.videos.titles(titles.length)}
      images={posters.filter((p): p is string => !!p)}
      icon={<IconBookmark size={28} />}
      data-tile-id={`watchlist:${list.id}`}
      onClick={onOpen}
      {...rest}
    />
  );
}

export const titleName = (t: WatchTitle) => (t.film ? videoName(t.film) : t.series.title || strings.videos.unknownSeries);

/** One title of a list: it opens on its page; its menu moves it or takes it out. */
function WatchRow({ title, onOpen, menu }: { title: WatchTitle; onOpen: () => void; menu: MenuItem[] }) {
  const poster = usePoster(title.film ? (title.film.poster ?? title.film.backdrop) : (title.series.poster ?? title.series.backdrop), 'tile');
  const facts = title.film
    ? [title.film.year ? String(title.film.year) : '', genresOf(title.film).slice(0, 3).join(', ')]
    : [title.series.year ? String(title.series.year) : '', strings.videos.episodes(title.series.episodes.length)];
  return (
    <div role="listitem">
      <ListRow
        icon={title.film ? <IconFileVideo size={18} /> : <IconMonitor size={18} />}
        picture={poster ?? null}
        title={titleName(title)}
        description={facts.filter(Boolean).join(' · ') || undefined}
        onClick={onOpen}
        // Back from the title's page returns the focus here.
        data-tile-id={`watch:${title.item.kind}:${title.item.key}`}
        actions={<Menu align="end" ariaLabel={strings.videos.episodeMenu(titleName(title))} items={menu} />}
      />
    </div>
  );
}

/** A watchlist's own page, opened over the lists (`useTitles`): Back says where it goes. */
export function OpenWatchlist({ list, shelves, onOpen, onBack, backLabel }: { list: Watchlist; shelves: Shelves; onOpen: (t: WatchTitle) => void; onBack: () => void; backLabel: string }) {
  const dialogs = useWatchlistDialogs();
  const notify = useNotify();
  const [query, setQuery] = useState('');
  const titles = useMemo(() => titlesOf(list.items, shelves.films, shelves.series), [list, shelves]);
  const failed = (e: unknown) => notify(strings.playlists.failed(String(e)), 'error');

  // Titles that are not in the list yet, for the search that adds them.
  const found = useMemo<WatchTitle[]>(() => {
    const match = matcher(query);
    if (!match) return [];
    const all: WatchTitle[] = [...shelves.films.map((film): WatchTitle => ({ item: itemOfFilm(film), film })), ...shelves.series.map((series): WatchTitle => ({ item: itemOfSeries(series), series }))];
    const inside = (t: WatchTitle) => titles.some((x) => (t.film ? x.film?.id === t.film.id : x.series?.id === t.series.id));
    return firstFew(all.filter((t) => match(titleName(t)) && !inside(t)), query, titleName, 8);
  }, [query, shelves, titles]);
  const art = usePosters(useMemo(() => found.map((t) => (t.film ? (t.film.poster ?? t.film.backdrop) : (t.series.poster ?? t.series.backdrop))), [found]), 'tile');
  const suggestions = found.map((t, i): ComboboxOption => ({
    id: `${t.item.kind}:${t.item.key}`,
    label: titleName(t),
    detail: (t.film?.year ?? t.series?.year) ? String(t.film?.year ?? t.series?.year) : undefined,
    icon: t.film ? <IconFileVideo size={16} /> : <IconMonitor size={16} />,
    picture: art[i] ?? null,
  }));
  const move = (from: number, to: number) => {
    // The titles the library does not have right now keep their place: only the ones shown move.
    const [a, b] = [titles[from].item, titles[to].item];
    const items = list.items.filter((x) => x !== a);
    items.splice(list.items.indexOf(b), 0, a);
    void setWatchItems(list.id, items).catch(failed);
  };
  return (
    <div className="mp-page">
      <PageNav backLabel={backLabel} onBack={onBack}>
        <Combobox
          variant="search"
          className="mp-search"
          value={query}
          onChange={setQuery}
          suggestions={suggestions}
          onPick={(option) => {
            const t = found.find((x) => `${x.item.kind}:${x.item.key}` === option.id);
            setQuery('');
            if (t) void addToWatchlist(list.id, t.item).catch(failed);
          }}
          placeholder={strings.watchlists.add}
        />
      </PageNav>
      <Card as="section" aria-label={list.name}>
        <CardHeader
          overline={strings.watchlists.one}
          title={list.name}
          subtitle={[list.description, strings.videos.titles(titles.length)].filter(Boolean).join(' · ')}
          actions={
            <>
              <IconButton label={strings.watchlists.rename} onClick={() => dialogs.edit(list)}>
                <IconEdit size={18} />
              </IconButton>
              <IconButton label={strings.watchlists.delete} onClick={() => dialogs.remove(list)}>
                <IconTrash size={18} />
              </IconButton>
            </>
          }
        />
        {titles.length === 0 ? (
          <Nothing size="sm" icon={<IconBookmark />} title={strings.empty.watchlist}>
            {strings.watchlists.empty}
          </Nothing>
        ) : (
          <div role="list" className="mp-episodes" aria-label={list.name}>
            {titles.map((t, i) => (
              <WatchRow
                key={`${t.item.kind}:${t.item.key}`}
                title={t}
                onOpen={() => onOpen(t)}
                menu={[
                  ...(i > 0 ? [{ key: 'up', label: strings.watchlists.up, onSelect: () => move(i, i - 1) }] : []),
                  ...(i < titles.length - 1 ? [{ key: 'down', label: strings.watchlists.down, onSelect: () => move(i, i + 1) }] : []),
                  { key: 'remove', label: strings.watchlists.remove, icon: <IconTrash size={16} />, onSelect: () => void setWatchItems(list.id, list.items.filter((x) => x !== t.item)).catch(failed) },
                ]}
              />
            ))}
          </div>
        )}
      </Card>
    </div>
  );
}
