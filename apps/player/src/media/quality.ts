/** What a video's picture is called: in letters for a badge, and in lines for a version's own name. */
import { strings } from '../strings';
import { lines as linesOf, tier } from './import/filters';
import { languageName } from './watching';

const SIZES = [
  [4320, 'uhd8'],
  [2160, 'uhd'],
  [1440, 'qhd'],
  [1080, 'fhd'],
  [720, 'hd'],
] as const;

/** Its badge (SD, HD, FHD, 2K, 4K, 8K) and what that stands for; nothing while its size is not known. */
export function quality(v: { width?: number | null; height?: number | null }): { short: string; name: string } | null {
  const lines = linesOf(v);
  if (!lines) return null;
  return strings.versions.quality[SIZES.find(([n]) => lines >= n * 0.9)?.[1] ?? 'sd'];
}

/** What a version is called when nobody said: its lines, HDR and cut; its file's name when none is known. */
export function versionText(v: { width?: number | null; height?: number | null; hdr?: string | null; edition?: string | null; fileName: string }): string {
  const lines = tier(v);
  return [lines ? strings.versions.lines(lines) : '', v.hdr ?? '', v.edition ?? ''].filter(Boolean).join(' · ') || v.fileName;
}

/** The languages of a file's tracks ("eng,jpn") by name, each once. */
export function languagesOf(...codes: (string | null | undefined)[]): string[] {
  return [...new Set(codes.flatMap((c) => (c ?? '').split(',')).filter(Boolean).map(languageName))];
}
