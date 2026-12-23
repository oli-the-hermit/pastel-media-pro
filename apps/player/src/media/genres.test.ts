import { describe, expect, it } from 'vitest';
import { strings } from '../strings';
import { genreArt } from './genres';

const light = (hex: string) =>
  [1, 3, 5]
    .map((at) => parseInt(hex.slice(at, at + 2), 16) / 255)
    .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4))
    .reduce((sum, c, i) => sum + c * [0.2126, 0.7152, 0.0722][i], 0);

describe('genreArt', () => {
  it('has a picture of its own for every genre the app names, and one for any other', () => {
    const other = genreArt('something-new');
    for (const key of Object.keys(strings.streaming.categories)) expect(genreArt(key), key).not.toBe(other);
  });

  it('is dark enough for white words (4.5 to 1), also where the shape lies under them', () => {
    for (const key of [...Object.keys(strings.streaming.categories), 'something-new']) {
      const { color } = genreArt(key);
      // The shape is white at 16%: the lightest the ground gets.
      const lit = `#${[1, 3, 5].map((at) => Math.round(parseInt(color.slice(at, at + 2), 16) * 0.84 + 255 * 0.16).toString(16).padStart(2, '0')).join('')}`;
      expect(1.05 / (light(color) + 0.05), key).toBeGreaterThanOrEqual(4.5);
      expect(1.05 / (light(lit) + 0.05), `${key}, over its shape`).toBeGreaterThanOrEqual(4.5);
    }
  });
});
