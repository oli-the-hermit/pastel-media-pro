import { describe, expect, it } from 'vitest';
import { near, nearness } from './listing';
import words from './near-words.json';

describe('names that are nearly the same', () => {
  it('forgives a typo as the search at MusicBrainz does (names.rs)', () => {
    for (const [a, b] of words.near) expect([near(a, b), near(b, a)], `${a} / ${b}`).toEqual([true, true]);
    for (const [a, b] of words.far) expect([near(a, b), near(b, a)], `${a} / ${b}`).toEqual([false, false]);
  });

  it('says how much of what was typed a text holds', () => {
    const score = nearness('les joyeaux de la princesse')!;
    expect(score('Les Joyaux De La Princesse')).toBeGreaterThan(0.9);
    expect(score('Les Joyaux De La Princesse')).toBeGreaterThan(score('Joyaux Princesse'));
    // The small words alone are nothing
    expect(score('Les amis de la nuit')).toBe(0);
    expect(nearness(' ')).toBeNull();
  });

  it('is quick over a large library', () => {
    const texts = Array.from({ length: 40_000 }, (_, i) => `Song ${i} by Artist ${i % 900} on Album ${i % 4000} wintering`);
    const score = nearness('wintring somewhere else')!;
    const began = performance.now();
    texts.forEach(score);
    expect(performance.now() - began).toBeLessThan(1500);
  });
});
