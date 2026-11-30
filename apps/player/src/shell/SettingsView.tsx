import { useState } from 'react';
import { EmptyState, Field, Select, Switch, Tabs } from '@pastel-studio/react';
import { LibraryFoldersSettings } from '../media/LibraryFolders';
import { OnlineSettings } from '../media/OnlineSettings';
import { StorageSettings } from '../media/StorageSettings';
import { LANGUAGE_CODES, languageName } from '../media/watching';
import { updateSettings, useSettings, type StartPage } from '../settings';
import { strings } from '../strings';

type SettingsTab = keyof typeof strings.settings.tabs;

const TABS = (Object.keys(strings.settings.tabs) as SettingsTab[]).map((key) => ({ key, label: strings.settings.tabs[key].label }));

const START_PAGES = (Object.keys(strings.general.startPages) as StartPage[]).map((value) => ({ value, label: strings.general.startPages[value] }));

/** General: where the app opens, and whether Streaming shows. Saved as soon as they change. */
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
          <LibraryFoldersSettings />
          <StorageSettings />
        </div>
      ) : tab === 'online' ? (
        <OnlineSettings />
      ) : tab === 'playback' ? (
        <PlaybackSettings />
      ) : tab === 'subtitles' ? (
        <SubtitleSettings />
      ) : (
        <EmptyState>{'empty' in current ? current.empty : null}</EmptyState>
      )}
    </Tabs>
  );
}
