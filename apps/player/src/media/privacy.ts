/**
 * Hiding (the desktop app's `privacy.rs`): labels that are hidden, NSFW titles that are hidden, and a person's own
 * word on what is NSFW. What is hidden never reaches the window, so there is nothing to filter here: after a change
 * the library and the labels are read again, and they come without it.
 */
import { isDesktop } from '@pastel-studio/desktop';
import { libraryChanged, type LibSeries, type LibVideo } from './library';
import { refreshOnline } from './online';
import { reloadOrganise } from './organise';
import { seriesKey } from './saved';

export type NsfwLine = 'adult' | 'mature';
export const NSFW_LINES: readonly NsfwLine[] = ['adult', 'mature'];

export interface PrivacyChoices {
  /** A PIN keeps the choices shut: nothing else is told. */
  locked: boolean;
  hasPin: boolean;
  /** Hidden titles are shown for now (until switched off, or the app closes). */
  shown: boolean;
  hideNsfw: boolean;
  line: NsfwLine;
  labels: { name: string; hidden: boolean }[];
}

export const NO_PRIVACY: PrivacyChoices = { locked: false, hasPin: false, shown: false, hideNsfw: false, line: 'adult', labels: [] };

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
}

/** What shows changed: the pages read the library, the labels and the counts again. */
function changed<T>(result: T): T {
  libraryChanged();
  void reloadOrganise();
  void refreshOnline();
  return result;
}

export const readPrivacy = (): Promise<PrivacyChoices> => (isDesktop() ? invoke<PrivacyChoices>('privacy_get') : Promise.resolve(NO_PRIVACY));

export const setPrivacy = (to: { shown?: boolean; hideNsfw?: boolean; line?: NsfwLine }): Promise<PrivacyChoices> =>
  invoke<PrivacyChoices>('privacy_set', { shown: to.shown ?? null, hideNsfw: to.hideNsfw ?? null, line: to.line ?? null }).then(changed);

export const hideLabel = (name: string, hidden: boolean): Promise<PrivacyChoices> => invoke<PrivacyChoices>('privacy_label', { name, hidden }).then(changed);

/** Sets a PIN, changes it, or takes it away (`pin` empty). */
export const setPin = (current: string, pin: string): Promise<PrivacyChoices> => invoke<PrivacyChoices>('privacy_pin', { current: current || null, pin: pin || null });

export const unlockPrivacy = (pin: string): Promise<PrivacyChoices> => invoke<PrivacyChoices>('privacy_unlock', { pin });

export const lockPrivacy = (): Promise<PrivacyChoices> => invoke<PrivacyChoices>('privacy_lock').then(changed);

/** What a mark is made of: a film or a clip, a series, or one episode. */
export type NsfwTitle = { video: LibVideo; series?: undefined; episode?: undefined } | { series: LibSeries; video?: undefined; episode?: undefined } | { episode: LibVideo; video?: undefined; series?: undefined };

export const isNsfw = (title: NsfwTitle): boolean => !!(title.episode ?? title.series ?? title.video)?.nsfw;

const itemOf = (title: NsfwTitle) =>
  title.series ? { kind: 'series', key: seriesKey(title.series) } : title.episode ? { kind: 'episode', key: title.episode.id } : { kind: 'film', key: title.video.id };

/** The person's own word on titles: NSFW or not. It is over what the app finds by itself. */
export async function markNsfw(titles: readonly NsfwTitle[], nsfw: boolean): Promise<void> {
  if (!isDesktop() || titles.length === 0) return;
  await invoke<void>('nsfw_mark', { items: titles.map(itemOf), nsfw });
  changed(undefined);
}

/** Whether NSFW titles are hidden right now: a title just marked is then gone, and its note says where it went. */
export async function nsfwHiddenNow(): Promise<boolean> {
  const choices = await readPrivacy().catch(() => NO_PRIVACY);
  // Shut with a PIN: nothing is told, so the note that gives nothing away is used.
  return !choices.locked && choices.hideNsfw && !choices.shown;
}

/** Opens the page on the web of a title someone is known for and the library does not have (IMDb, else TMDB). */
export const openKnownPage = (kind: string, id: number): Promise<void> => invoke<void>('known_page_open', { kind, id });
