/**
 * What watching a video needs to know, worked out from its tracks, its chapters and its series. No React and no
 * engine here: plain functions, tested on their own.
 */
import { strings } from '../strings';
import type { LibVideo } from './library';
import { hasFile } from './parts';

/** An audio or subtitle track of the file that is open (the desktop app's `engine_tracks`). */
export interface Track {
  /** The engine's number of it, among its kind. */
  id: number;
  kind: 'audio' | 'sub';
  /** "eng", "ja"… */
  language: string | null;
  title: string | null;
  codec: string | null;
  channels: string | null;
  selected: boolean;
  /** A file beside the video, or one the person added. */
  external: boolean;
  forced: boolean;
}

export interface FileChapter {
  /** Seconds. */
  start: number;
  /** Empty when the file does not name it. */
  title: string;
}

/** A track as it is remembered: another file of the series has other numbers. */
export interface TrackChoice {
  language: string | null;
  title: string | null;
  /** Its place among its kind, when nothing else tells it apart. */
  index: number;
}

/** What a person chose for a film, or for a whole series (`choices.rs`). */
export interface Choice {
  audio: TrackChoice | null;
  subtitles: TrackChoice | 'off' | null;
}

// ── Languages ──

/** The languages offered in Settings, with the codes files use for them. */
const LANGUAGES: Record<string, string> = {
  en: 'en,eng', es: 'es,spa', fr: 'fr,fre,fra', de: 'de,ger,deu', it: 'it,ita', pt: 'pt,por', nl: 'nl,dut,nld', sv: 'sv,swe', da: 'da,dan',
  no: 'no,nor,nob', fi: 'fi,fin', pl: 'pl,pol', cs: 'cs,cze,ces', hu: 'hu,hun', ro: 'ro,rum,ron', el: 'el,gre,ell', tr: 'tr,tur', ru: 'ru,rus',
  uk: 'uk,ukr', he: 'he,heb', ar: 'ar,ara', hi: 'hi,hin', th: 'th,tha', vi: 'vi,vie', id: 'id,ind', ja: 'ja,jpn', ko: 'ko,kor', zh: 'zh,chi,zho',
};
export const LANGUAGE_CODES = Object.keys(LANGUAGES);

/** A language's name for its code ("jpn" → "Japanese"); the code when it isn't known. */
export function languageName(code: string): string {
  const known = LANGUAGE_CODES.find((k) => LANGUAGES[k].split(',').includes(code.toLowerCase()));
  try {
    return new Intl.DisplayNames(['en'], { type: 'language' }).of(known ?? code) ?? code;
  } catch {
    return code;
  }
}

/** Every code of a language, for the engine, which compares them with what files say. */
export const codesOf = (code: string) => LANGUAGES[code] ?? code;

/** "jpn" and "ja" are the same language. */
function sameLanguage(a: string | null, b: string | null): boolean {
  if (!a || !b) return a === b;
  const of = (c: string) => LANGUAGE_CODES.find((k) => LANGUAGES[k].split(',').includes(c.toLowerCase())) ?? c.toLowerCase();
  return of(a) === of(b);
}

/** How a file should start: the languages that come first, and whether subtitles show (the engine's `Languages`). */
export interface StartLanguages {
  audio: string;
  subtitles: string;
  subtitles_off: boolean;
}

/** From what was chosen for this title, or else from Settings (`''` the file's own; subtitles also `'off'`). */
export function startLanguages(choice: Choice | null, audio: string, subtitles: string): StartLanguages {
  const subs = choice?.subtitles;
  return {
    audio: choice?.audio?.language ?? (audio ? codesOf(audio) : ''),
    subtitles: subs && subs !== 'off' ? (subs.language ?? '') : subtitles && subtitles !== 'off' ? codesOf(subtitles) : '',
    subtitles_off: subs ? subs === 'off' : subtitles === 'off',
  };
}

// ── Tracks ──

/** "English · 5.1 · Commentary"; a track that says nothing of itself is "Track 2". */
export function trackLabel(track: Track, index: number): string {
  const language = track.language ? languageName(track.language) : '';
  const surround = track.channels && /^\d\.\d/.test(track.channels) ? track.channels.split('(')[0] : '';
  const title = track.title && track.title.toLowerCase() !== language.toLowerCase() ? track.title : '';
  const said = [language, title, surround, track.forced && !/forced/i.test(title) ? strings.watch.forced : '', track.external ? strings.details.external : ''].filter(Boolean);
  return said.length > 0 ? said.join(' · ') : strings.watch.track(index + 1);
}

export function describeTrack(tracks: Track[], track: Track): TrackChoice {
  return { language: track.language, title: track.title, index: tracks.filter((t) => t.kind === track.kind).findIndex((t) => t.id === track.id) };
}

/**
 * The track of this file that a choice means: the same language, then the same title, then the same place. Nothing
 * when the file has no track of that language: it then plays as it would by itself.
 */
export function findTrack(tracks: Track[], kind: Track['kind'], wanted: TrackChoice): Track | null {
  const ofKind = tracks.filter((t) => t.kind === kind);
  let best: Track | null = null;
  let bestScore = -1;
  ofKind.forEach((t, i) => {
    if (!sameLanguage(t.language, wanted.language)) return;
    const score = ((t.title ?? '') === (wanted.title ?? '') ? 2 : 0) + (i === wanted.index ? 1 : 0);
    if (score > bestScore) {
      best = t;
      bestScore = score;
    }
  });
  // With no language to go by, only the same title or place says it is the same one.
  return best && (wanted.language || bestScore > 0) ? best : null;
}

// ── Chapters ──

/** The chapters worth showing: more than one, each with a name (a number when the file gives none, or only a time). */
export function shownChapters(chapters: FileChapter[]): { start: number; title: string }[] {
  if (chapters.length < 2) return [];
  return chapters.map((c, i) => ({ start: c.start, title: !c.title || /^[\d:.,\s]+$/.test(c.title) ? strings.watch.chapter(i + 1) : c.title }));
}

const INTRO = /^(op|opening|opening credits|opening titles?|intro|introduction|title sequence|main titles?|theme( song)?)(\s*\d+)?$/i;
const RECAP = /^(recap|previously( on.*)?|last time.*|summary)(\s*\d+)?$/i;
const CREDITS = /^(ed|ending|end credits|credits|end titles?|closing( credits)?|outro)(\s*\d+)?$/i;
/** An opening longer than this is not one. */
const SKIP_MAX = 5 * 60;

export interface Skip {
  kind: 'intro' | 'recap' | 'credits';
  from: number;
  to: number;
}

/** What can be skipped, by the chapters' names alone. */
export function skipsOf(chapters: FileChapter[], duration: number): Skip[] {
  // Some discs name what comes before the opening "Intro": it is the story, not the titles.
  const hasOpening = chapters.some((c) => /^(op|opening)/i.test(c.title.trim()));
  const out: Skip[] = [];
  chapters.forEach((c, i) => {
    const name = c.title.trim();
    const to = chapters[i + 1]?.start;
    // The last one has nothing after it to skip to: the end of the film is the up-next card's.
    if (to === undefined || to - c.start > SKIP_MAX || to - c.start < 5) return;
    if (INTRO.test(name) && !(hasOpening && /^intro/i.test(name)) && c.start < duration / 2) out.push({ kind: 'intro', from: c.start, to });
    else if (RECAP.test(name) && c.start < duration / 2) out.push({ kind: 'recap', from: c.start, to });
    else if (CREDITS.test(name) && c.start > duration / 2) out.push({ kind: 'credits', from: c.start, to });
  });
  return out;
}

/** How long the skip button stays when nobody moves; moving brings it back with the controls. */
export const SKIP_SHOWN = 12;

// ── What plays next ──

/** How long the up-next card counts, and how many videos may start by themselves before it asks. */
export const COUNTDOWN = 10;
export const ASK_AFTER = 3;

/** When the up-next card comes up: where the credits start, when the file says and nothing follows them, or else for the last seconds. */
export function upNextFrom(duration: number, chapters: FileChapter[]): number {
  const last = chapters[chapters.length - 1];
  if (chapters.length > 1 && last.start > duration * 0.8 && CREDITS.test(last.title.trim())) return last.start;
  return Math.max(0, duration - COUNTDOWN);
}

const sameEpisode = (a: LibVideo, b: LibVideo) => a.season === b.season && a.episode != null && a.episode === b.episode;

/**
 * What comes after (or before) a video in a list: the next one that can be played and is not another copy of the same
 * episode. A season's end goes on with the next season, never with the specials. The video is found by any of its
 * files: the copy that plays may be another than the one the list shows it by.
 */
export function neighbour(list: LibVideo[], video: LibVideo, dir: 1 | -1 = 1): LibVideo | null {
  const at = list.findIndex((v) => hasFile(v, video));
  if (at < 0) return null;
  for (let i = at + dir; i >= 0 && i < list.length; i += dir) {
    const v = list[i];
    if (v.missing || sameEpisode(v, video)) continue;
    return (v.season === 0) === (video.season === 0) ? v : null;
  }
  return null;
}
