import { useMemo, type ButtonHTMLAttributes } from 'react';
import {
  BrowseLayout, CardHeader, IconEdit, IconLayers, IconPin, IconTag, IconTrash, Menu, TitleTile, Toolbar, ToolbarSpacer, tidyMenuItems, type MenuItem,
} from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import type { Play } from './history';
import { usePosters, type LibSeries, type LibVideo } from './library';
import { titlesWith, updateCollection, useOrganise, type Collection, type OrgTitle } from './organise';
import { useOrganiseDialogs } from './OrganiseDialogs';
import { PageNav } from './PageNav';
import { Nothing } from './States';
import { SelectButton, SelectionActions, useSelecting } from './Selecting';
import type { Shelves } from './streaming';
import { SeriesGrid, VideoGrid } from './VideoPages';

type History = ReadonlyMap<string, Play>;

/** What a page of a person's own lists is of: one label, by its name, or one collection. */
export type OrganisedBy = { label: string } | { collection: number };

/** A label or a collection as a tile: its name, how many titles, and the posters of its first four. */
export function OrganisedTile({ name, titles, pinned = false, id, icon, onOpen, ...rest }: { name: string; titles: Shelves; pinned?: boolean; id: string; icon: 'label' | 'collection'; onOpen: () => void } & Pick<ButtonHTMLAttributes<HTMLButtonElement>, 'tabIndex'>) {
  const all = useMemo(() => [...titles.films, ...titles.series, ...titles.clips, ...titles.verticals], [titles]);
  const posters = usePosters(useMemo(() => all.slice(0, 4).map((t) => t.poster ?? t.backdrop ?? null), [all]), 'tile');
  return (
    <TitleTile
      shape="poster"
      title={name}
      subtitle={[strings.videos.titles(all.length), pinned ? strings.organise.pinned : ''].filter(Boolean).join(' · ')}
      images={posters.filter((p): p is string => !!p)}
      icon={icon === 'label' ? <IconTag size={32} /> : <IconLayers size={32} />}
      data-tile-id={id}
      onClick={onOpen}
      {...rest}
    />
  );
}

/** What can be done with a collection itself: its name, whether it is a row on Home, and deleting it. */
export function useCollectionMenu(): (collection: Collection) => MenuItem[] {
  const dialogs = useOrganiseDialogs();
  const notify = useNotify();
  return (c) => [
    { key: 'pin', label: c.pinned ? strings.organise.unpin : strings.organise.pin, icon: <IconPin size={16} />, onSelect: () => void updateCollection(c.id, { pinned: !c.pinned }).catch((e) => notify(strings.playlists.failed(String(e)), 'error')) },
    { key: 'rename', label: strings.organise.rename, icon: <IconEdit size={16} />, onSelect: () => dialogs.renameCollection(c) },
    { key: 'delete', label: strings.organise.delete, icon: <IconTrash size={16} />, onSelect: () => dialogs.removeCollection(c) },
  ];
}

/**
 * The page of one label or one collection: the library's films, series and clips that have it, each kind in a grid
 * of its own. Its name can be changed and it can be deleted (a collection also pinned) from the menu beside the
 * name; Select ticks several of its titles to act on them together.
 */
export function OrganisedPage({ by, shelves, history, onOpenFilm, onOpenSeries, onBack, backLabel }: {
  by: OrganisedBy;
  shelves: Shelves;
  history: History;
  onOpenFilm: (film: LibVideo) => void;
  onOpenSeries: (series: LibSeries) => void;
  onBack: () => void;
  backLabel: string;
}) {
  const org = useOrganise();
  const dialogs = useOrganiseDialogs();
  const collectionMenu = useCollectionMenu();
  const found = useMemo(() => titlesWith(org, shelves, by), [org, shelves, by]);
  const listed = useMemo<OrgTitle[]>(() => [...found.films.map((video) => ({ video })), ...found.series.map((series) => ({ series })), ...found.clips.map((video) => ({ video })), ...found.verticals.map((video) => ({ video }))], [found]);
  const selecting = useSelecting(listed);

  const collection = 'collection' in by ? org.collections.find((c) => c.id === by.collection) : undefined;
  const label = 'label' in by ? (org.labels.find((l) => l.name.toLocaleLowerCase() === by.label.toLocaleLowerCase())?.name ?? by.label) : undefined;
  const name = label ?? collection?.name ?? '';
  const menu: MenuItem[] = tidyMenuItems(
    collection
      ? collectionMenu(collection)
      : [
          { key: 'rename', label: strings.organise.rename, icon: <IconEdit size={16} />, onSelect: () => dialogs.renameLabel(name) },
          { key: 'delete', label: strings.organise.delete, icon: <IconTrash size={16} />, onSelect: () => dialogs.removeLabel(name) },
        ],
  );

  const parts = [
    { key: 'film', count: found.films.length, grid: <VideoGrid videos={found.films} history={history} label={strings.streaming.kinds.film} onOpen={onOpenFilm} selecting={selecting} /> },
    { key: 'series', count: found.series.length, grid: <SeriesGrid series={found.series} history={history} label={strings.streaming.kinds.series} onOpen={onOpenSeries} selecting={selecting} /> },
    { key: 'clip', count: found.clips.length, grid: <VideoGrid videos={found.clips} history={history} label={strings.streaming.kinds.clip} onOpen={onOpenFilm} selecting={selecting} /> },
    { key: 'vertical', count: found.verticals.length, grid: <VideoGrid videos={found.verticals} history={history} label={strings.streaming.kinds.vertical} onOpen={onOpenFilm} selecting={selecting} shape="tall" /> },
  ].filter((p) => p.count > 0) as { key: 'film' | 'series' | 'clip' | 'vertical'; count: number; grid: JSX.Element }[];

  // A shelf (ux.md §6, the restyle): Back, then Select and the menu of the label or the collection, at the
  // top; what it is, its name and its titles below. No cards (2026-12-23).
  return (
    <>
      <BrowseLayout
        bare
        label={name}
        toolbar={
          <Toolbar label={strings.organise.controls} className="mp-toolbar">
            <PageNav inline backLabel={backLabel} onBack={onBack} />
            <ToolbarSpacer />
            {listed.length > 0 ? <SelectButton selecting={selecting} /> : undefined}
            <Menu align="end" ariaLabel={strings.organise.menuOf(name)} items={menu} triggerSurface={0} />
          </Toolbar>
        }
      >
        <div className="mp-parts">
          <CardHeader
            overline={label !== undefined ? strings.organise.label : strings.organise.collection}
            title={name}
            subtitle={[strings.videos.titles(listed.length), collection?.pinned ? strings.organise.pinned : ''].filter(Boolean).join(' · ')}
          />
          {listed.length === 0 ? (
            <Nothing size="page" icon={label !== undefined ? <IconTag /> : <IconLayers />} title={label !== undefined ? strings.empty.label : strings.empty.collection}>
              {label !== undefined ? strings.organise.emptyLabel : strings.organise.emptyCollection}
            </Nothing>
          ) : parts.length === 1 ? (
            parts[0].grid
          ) : (
            parts.map((p) => (
              <section key={p.key} className="mp-section" aria-label={strings.streaming.kinds[p.key]}>
                <h3 className="mp-heading-sm">{strings.streaming.kinds[p.key]}</h3>
                {p.grid}
              </section>
            ))
          )}
        </div>
      </BrowseLayout>
      <SelectionActions selecting={selecting} />
    </>
  );
}
