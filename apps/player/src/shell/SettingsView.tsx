import { useState } from 'react';
import { EmptyState, Field, Select, Switch, Tabs } from '@pastel-studio/react';
import { LibraryFoldersSettings } from '../media/LibraryFolders';
import { OnlineSettings } from '../media/OnlineSettings';
import { PrivacySettings } from '../media/PrivacySettings';
import { StorageSettings } from '../media/StorageSettings';
import { ALBUM_SHARES, type AlbumShare } from '../media/music';
import { LANGUAGE_CODES, languageName } from '../media/watching';
import { BIG_PICTURE_SIZES, updateSettings, useSettings, type BigPictureSize, type StartPage } from '../settings';
import { strings } from '../strings';

type SettingsTab = keyof typeof strings.settings.tabs;

const TABS = (Object.keys(strings.settings.tabs) as SettingsTab[]).map((key) => ({ key, label: strings.settings.tabs[key].label }));

const START_PAGES = (Object.keys(strings.general.startPages) as StartPage[]).map((value) => ({ value, label: strings.general.startPages[value] }));
const BIG_PICTURE_SIZE_OPTIONS = BIG_PICTURE_SIZES.map((size) => ({ value: String(size), label: strings.bigPicture.sizes[size] }));

/** General: where the app opens, whether Streaming shows, and Big Picture. Saved as soon as they change. */
function GeneralSettings() {
  const settings = useSettings();
  return (
    <div className="mp-settings">
      <Field label={strings.general.startOn} hint={strings.general.startOnHint} htmlFor="mp-start-on">
        <Select id="mp-start-on" value={settings.startOn} options={START_PAGES} onChange={(startOn) => updateSettings({ startOn })} />
      </Field>
      <Switch
        label={strings.general.showStreaming}
        hint={strings.general.showStreamingHint}
        checked={settings.showStreaming}
        onChange={(showStreaming) => updateSettings({ showStreaming })}
      />
      <Switch
        label={strings.bigPicture.start}
        hint={strings.bigPicture.startHint}
        checked={settings.startInBigPicture}
        onChange={(startInBigPicture) => updateSettings({ startInBigPicture })}
      />
      <Field label={strings.bigPicture.size} hint={strings.bigPicture.sizeHint} htmlFor="mp-big-picture-size">
        <Select
          id="mp-big-picture-size"
          value={String(settings.bigPictureSize)}
          options={BIG_PICTURE_SIZE_OPTIONS}
          onChange={(size) => updateSettings({ bigPictureSize: Number(size) as BigPictureSize })}
        />
      </Field>
      <Switch
        label={strings.bigPicture.offerSetting}
        hint={strings.bigPicture.offerSettingHint}
        checked={settings.offerBigPicture}
        onChange={(offerBigPicture) => updateSettings({ offerBigPicture })}
      />
    </div>
  );
}

const ALBUM_SHARE_OPTIONS = ALBUM_SHARES.map((share) => ({ value: String(share), label: strings.music.albumShares[share] }));

/** Library, its first part: how much of an album must be here for it to show in Albums (ux.md §6). */
function AlbumsShownSetting() {
  const settings = useSettings();
  return (
    <div className="mp-settings">
      <Field label={strings.music.albumsShown} hint={strings.music.albumsShownHint} htmlFor="mp-albums-shown">
        <Select id="mp-albums-shown" value={String(settings.albumShare)} options={ALBUM_SHARE_OPTIONS} onChange={(share) => updateSettings({ albumShare: Number(share) as AlbumShare })} />
      </Field>
    </div>
  );
}

const LANGUAGES = LANGUAGE_CODES.map((value) => ({ value, label: languageName(value) })).sort((a, b) => a.label.localeCompare(b.label));
const AUDIO = [{ value: '', label: strings.watching.ownAudio }, ...LANGUAGES];
const SUBTITLES = [{ value: '', label: strings.watching.ownSubtitles }, { value: 'off', label: strings.watching.noSubtitles }, ...LANGUAGES];

/** Playback: what happens at an episode's end, and the language films are heard in. */
function PlaybackSettings() {
  const settings = useSettings();
  return (
    <div className="mp-settings">
      <Switch label={strings.watching.playNext} hint={strings.watching.playNextHint} checked={settings.playNext} onChange={(playNext) => updateSettings({ playNext })} />
      <Field label={strings.watching.audio} hint={strings.watching.audioHint} htmlFor="mp-audio-language">
        <Select id="mp-audio-language" value={settings.audioLanguage} options={AUDIO} onChange={(audioLanguage) => updateSettings({ audioLanguage })} />
      </Field>
    </div>
  );
}

/** Subtitles: the language that comes first. How they look comes with the subtitle editor. */
function SubtitleSettings() {
  const settings = useSettings();
  return (
    <div className="mp-settings">
      <Field label={strings.watching.subtitles} hint={strings.watching.subtitlesHint} htmlFor="mp-subtitle-language">
        <Select id="mp-subtitle-language" value={settings.subtitleLanguage} options={SUBTITLES} onChange={(subtitleLanguage) => updateSettings({ subtitleLanguage })} />
      </Field>
    </div>
  );
}

/** Settings, in the account menu's dialog: one tab per area. */
export function SettingsView() {
  const [tab, setTab] = useState<SettingsTab>('general');
  const current = strings.settings.tabs[tab];
  return (
    <Tabs tabs={TABS} value={tab} onChange={(key) => setTab(key as SettingsTab)} ariaLabel={strings.settings.ariaLabel}>
      {tab === 'general' ? (
        <GeneralSettings />
      ) : tab === 'library' ? (
        // The folders, then the pictures kept of what is in them
        <div className="mp-settings-parts">
          <AlbumsShownSetting />
          <LibraryFoldersSettings />
          <StorageSettings />
        </div>
      ) : tab === 'online' ? (
        <OnlineSettings />
      ) : tab === 'playback' ? (
        <PlaybackSettings />
      ) : tab === 'subtitles' ? (
        <SubtitleSettings />
      ) : tab === 'privacy' ? (
        <PrivacySettings />
      ) : (
        <EmptyState>{'empty' in current ? current.empty : null}</EmptyState>
      )}
    </Tabs>
  );
}
