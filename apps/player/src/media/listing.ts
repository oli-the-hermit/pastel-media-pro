/**
 * What every list of the library shares: how a name is compared, filed under its letter and searched. Plain
 * functions, used by Music (music.ts) and Streaming (streaming.ts).
 */

/** Lower case, without accents or punctuation: "Pokémon" is found by "pokemon", "AC/DC" by "acdc" or "ac dc". */
export function fold(s: string): string {
  return s
    .normalize('NFD')
    .replace(/\p{M}/gu, '')
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, ' ')
    .trim();
}

const collator = new Intl.Collator(undefined, { sensitivity: 'base', numeric: true });
/** A–Z as people file names: "The Quiet Hours" under Q; nameless ones last. */
const filed = (s: string) => fold(s).replace(/^(?:the|a|an|el|la|los|las|le|les) (?=\S)/, '');

/** Compares two items by name, as people file them. */
export function byName<T>(name: (x: T) => string): (a: T, b: T) => number {
  return (a, b) => {
    const [x, y] = [filed(name(a)), filed(name(b))];
    if (!x || !y) return x ? -1 : y ? 1 : 0;
    return collator.compare(x, y);
  };
}

/** The latest first by `value`; the ones that share it (or have none) by name. */
export function latestFirst<T>(value: (x: T) => number, name: (x: T) => string): (a: T, b: T) => number {
  const az = byName(name);
  return (a, b) => value(b) - value(a) || az(a, b);
}

/** Every word typed is in the text, each at the start of a word: "pol ni" finds "Polar Nights". Nothing typed: null. */
export function matcher(query: string): ((text: string) => boolean) | null {
  const words = fold(query).split(' ').filter(Boolean);
  if (words.length === 0) return null;
  return (text) => {
    const t = ` ${fold(text)}`;
    return words.every((w) => t.includes(` ${w}`));
  };
}

/** How many letters are to be changed, added, left out or swapped with their neighbour to make one word the other. */
function apart(a: string[], b: string[]): number {
  let [before, last] = [[] as number[], Array.from({ length: b.length + 1 }, (_, j) => j)];
  for (let i = 1; i <= a.length; i++) {
    const row = [i];
    for (let j = 1; j <= b.length; j++) {
      row[j] = Math.min(last[j] + 1, row[j - 1] + 1, last[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) row[j] = Math.min(row[j], before[j - 2] + 1);
    }
    [before, last] = [last, row];
  }
  return last[b.length];
}

/**
 * One word with a typo in it: a letter off in a word of five or more, two in one of nine or more; a number has no
 * typos. The same rule finds albums at MusicBrainz (`names.rs`): both are tested against `near-words.json`.
 */
export function near(a: string, b: string): boolean {
  if (a === b) return true;
  if (/^\d*$/.test(a) || /^\d*$/.test(b)) return false;
  const [x, y] = [[...a], [...b]];
  const shorter = Math.min(x.length, y.length);
  const allowed = shorter < 5 ? 0 : shorter < 9 ? 1 : 2;
  return allowed > 0 && Math.abs(x.length - y.length) <= allowed && apart(x, y) <= allowed;
}

/** Words that say little: typed, they count for nearly nothing. */
const SMALL = new Set('the a an of and in on at to for by with de la le les l d el los las du des et en un une y o e il di da der die das und von'.split(' '));
/** A typo's word is nearly the word; and this much of what was typed must be found. */
const [NEARLY, ENOUGH] = [0.85, 0.6];

/**
 * For a search that found nothing as it was typed: how much of it a text holds, 0 to 1, typos forgiven and a word or
 * two missing. Long words count for more. 0 is too little to be shown. Nothing typed: null.
 */
export function nearness(query: string): ((text: string) => number) | null {
  const typed = [...new Set(fold(query).split(' ').filter(Boolean))].map((word) => ({ word, weight: SMALL.has(word) ? 0.25 : 0.6 + 0.1 * Math.min([...word].length, 8) }));
  if (typed.length === 0) return null;
  const all = typed.reduce((sum, t) => sum + t.weight, 0);
  // A library says the same words again and again: each is compared once.
  const seen = new Map<string, number[]>();
  const compared = (word: string) => {
    let of = seen.get(word);
    if (!of) {
      of = typed.map((t) => (word.startsWith(t.word) ? 1 : near(t.word, word) || near(t.word, word.slice(0, t.word.length)) ? NEARLY : 0));
      seen.set(word, of);
    }
    return of;
  };
  return (text) => {
    const best = typed.map(() => 0);
    for (const word of fold(text).split(' ')) compared(word).forEach((v, i) => (best[i] = Math.max(best[i], v)));
    const found = typed.reduce((sum, t, i) => sum + t.weight * best[i], 0) / all;
    return found >= ENOUGH ? found : 0;
  };
}

/** The items a search comes nearest to, the nearest first; of those as near, the one with the fewest words beside them. */
export function nearest<T>(items: readonly T[], score: (text: string) => number, text: (x: T) => string, name: (x: T) => string): T[] {
  const az = byName(name);
  return items
    .map((item) => {
      const said = text(item);
      return { item, near: score(said), words: said.split(/\s+/).length };
    })
    .filter((x) => x.near > 0)
    .sort((a, b) => b.near - a.near || a.words - b.words || az(a.item, b.item))
    .map((x) => x.item);
}

/** The same items in a random order (Shuffle). */
export function shuffled<T>(items: readonly T[]): T[] {
  const out = [...items];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}

/** A few of a search's finds for its list of suggestions: the names that start with what was typed first. */
export function firstFew<T>(items: T[], query: string, name: (x: T) => string, few: number): T[] {
  const q = fold(query);
  const starts = (x: T) => (fold(name(x)).startsWith(q) ? 0 : 1);
  const az = byName(name);
  return [...items].sort((a, b) => starts(a) - starts(b) || az(a, b)).slice(0, few);
}
