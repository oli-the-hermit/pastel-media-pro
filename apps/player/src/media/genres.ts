/**
 * A genre's picture (ux.md §6, 2026-12-20): a colour dark enough for white words in either theme, and one large
 * shape at its right edge, drawn in a 90×104 box. Every genre the app names has its own; one it does not know is grey.
 */
export interface GenreArt {
  color: string;
  shape: string;
}

const PLANET = 'M50 34a26 26 0 1 1 0 52 26 26 0 0 1 0-52zM78 18a8 8 0 1 1 0 16 8 8 0 0 1 0-16z';
const BOLT = 'M60 4 24 60h26l-12 44 44-60H54z';
const SHIELD = 'M50 10l36 13v30c0 24-14 37-36 47-22-10-36-23-36-47V23z';

const GENRES: Record<string, GenreArt> = {
  drama: { color: '#6B3A4C', shape: 'M60 28a34 34 0 1 1 0 68 34 34 0 0 1 0-68z' },
  comedy: { color: '#73540F', shape: 'M14 50h72a36 36 0 0 1-72 0z' },
  thriller: { color: '#2F4A63', shape: 'M90 0v104L20 52z' },
  action: { color: '#7C3B22', shape: BOLT },
  'science-fiction': { color: '#3B3F7A', shape: PLANET },
  horror: { color: '#2F4B36', shape: 'M30 104V50a26 26 0 0 1 52 0v54z' },
  adventure: { color: '#1F5A58', shape: 'm4 104 36-66 20 34 12-18 28 50z' },
  anime: { color: '#8A2F55', shape: 'M52 14a38 38 0 1 0 0 76 38 38 0 0 0 0-76zm0 14a24 24 0 1 1 0 48 24 24 0 0 1 0-48zm0 12a12 12 0 1 0 0 24 12 12 0 0 0 0-24z' },
  animation: { color: '#5B4A9A', shape: 'M14 74a9 9 0 1 1 0 18 9 9 0 0 1 0-18zM42 44a15 15 0 1 1 0 30 15 15 0 0 1 0-30zM78 4a24 24 0 1 1 0 48 24 24 0 0 1 0-48z' },
  crime: { color: '#454A57', shape: 'M16 0h10v104H16zM38 0h10v104H38zM60 0h10v104H60zM82 0h8v104h-8z' },
  documentary: { color: '#365C2E', shape: 'M28 22h62v14H28zM12 46h78v14H12zM40 70h50v14H40z' },
  family: { color: '#8A4418', shape: 'M50 16 92 54v50H10V54z' },
  fantasy: { color: '#6A3A82', shape: 'M52 8c4 28 14 38 40 44-26 6-36 16-40 44-4-28-14-38-40-44 26-6 36-16 40-44z' },
  history: { color: '#6B4A2B', shape: 'M50 14l40 24H10zM16 44h12v40H16zM44 44h12v40H44zM72 44h12v40H72zM10 90h80v14H10z' },
  music: { color: '#1E5C7A', shape: 'M36 24l48-12v62a14 12 0 1 1-10-11V34l-28 7v45a14 12 0 1 1-10-11z' },
  mystery: { color: '#3A3560', shape: 'M44 12a32 32 0 1 0 18 58l20 22 10-9-21-23a32 32 0 0 0-27-48zm0 12a20 20 0 1 1 0 40 20 20 0 0 1 0-40z' },
  news: { color: '#34526B', shape: 'M16 18h74v30H16zM16 58h32v34H16zM56 58h34v8H56zM56 72h34v8H56zM56 86h34v6H56z' },
  reality: { color: '#7A3366', shape: 'M22 22h62a8 8 0 0 1 8 8v42a8 8 0 0 1-8 8H22a8 8 0 0 1-8-8V30a8 8 0 0 1 8-8zM34 88h38v8H34z' },
  romance: { color: '#93304A', shape: 'M52 92C22 70 12 54 12 38a20 20 0 0 1 40-6 20 20 0 0 1 40 6c0 16-10 32-40 54z' },
  talk: { color: '#2B5F4A', shape: 'M20 18h72v52H52L32 92V70H20z' },
  war: { color: '#4E5228', shape: SHIELD },
  western: { color: '#84491F', shape: 'M14 68a38 38 0 0 1 76 0zM4 76h86v8H4zM20 92h70v6H20z' },
  'action-adventure': { color: '#7C3B22', shape: BOLT },
  'scifi-fantasy': { color: '#3B3F7A', shape: PLANET },
  'war-politics': { color: '#4E5228', shape: SHIELD },
};
const OTHER: GenreArt = { color: '#4A4A50', shape: 'M60 28a34 34 0 1 1 0 68 34 34 0 0 1 0-68z' };

export const genreArt = (category: string): GenreArt => GENRES[category] ?? OTHER;
