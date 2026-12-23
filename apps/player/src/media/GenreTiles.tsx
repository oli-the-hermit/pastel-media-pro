import { useEffect, useRef, useState } from 'react';
import { CategoryTile, MediaRow, TextButton } from '@pastel-studio/react';
import { strings } from '../strings';
import { genreArt } from './genres';
import { categoriesIn, categoryName, inCategory } from './streaming';

/**
 * The genres of a shelf as a row of pictures, those with the most titles first (ux.md §6, 2026-12-20); nothing without
 * any. "See all" opens the row into lines with every genre by its name, in its place.
 */
export function GenresRow({ shelf, titles, onOpen }: {
  shelf: 'movies' | 'series';
  titles: { categories?: string[] }[];
  /** Opens a genre's page; `from` is the tile the focus returns to. */
  onOpen: (category: string, from: string) => void;
}) {
  const [all, setAll] = useState(false);
  const less = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (all) less.current?.focus({ preventScroll: true });
  }, [all]);
  const genres = categoriesIn(titles).map((category) => ({ category, count: inCategory(titles, category).length }));
  if (genres.length === 0) return null;
  if (!all) genres.sort((a, b) => b.count - a.count);
  const name = strings.streaming.categoriesRow;
  const tiles = genres.map(({ category, count }) => {
    const id = `genre:${category}`;
    return <CategoryTile key={category} label={categoryName(category)} count={strings.streaming.counts[shelf](count)} {...genreArt(category)} data-tile-id={id} onClick={() => onOpen(category, id)} />;
  });
  if (!all) {
    return (
      <MediaRow title={name} data-row-id="genres" onSeeAll={() => setAll(true)}>
        {tiles}
      </MediaRow>
    );
  }
  return (
    <section className="mp-section" aria-label={name}>
      <header className="mp-panel-head">
        <h2 className="mp-heading-sm">{name}</h2>
        <TextButton ref={less} onClick={() => setAll(false)}>
          {strings.streaming.fewerCategories}
        </TextButton>
      </header>
      <div className="mp-genres">{tiles}</div>
    </section>
  );
}
