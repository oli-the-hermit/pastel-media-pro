import { AppearancePanel, EmptyState, IconBug, IconHelp, IconPalette, IconSettings, IconUser, type AccountView } from '@pastel-studio/react';
import { strings } from '../strings';
import { themeStore, type useAppearance } from '../theme';
import { SettingsView, type SettingsTab } from './SettingsView';
import { TroubleshootingView } from './TroubleshootingView';

type Appearance = ReturnType<typeof useAppearance>;

/** The menu's entry that opens Help, a dialog with pages of its own (`HelpDialog`): `App` opens that one instead. */
export const HELP = 'help';

/** The account menu's views: Profile, Appearance (the shared one), Settings, Help and Troubleshooting. About is a page of Help. */
export function accountViews({ mode, setMode, accent, setAccent }: Appearance, settingsTab?: SettingsTab): AccountView[] {
  return [
    {
      key: 'profile',
      label: strings.account.profile,
      icon: <IconUser />,
      render: () => <EmptyState>{strings.account.profileEmpty}</EmptyState>,
    },
    {
      key: 'appearance',
      label: strings.account.appearance,
      icon: <IconPalette />,
      render: () => (
        <AppearancePanel
          theme={mode}
          onThemeChange={setMode}
          accent={accent}
          onAccentChange={setAccent}
          recent={themeStore.recent()}
          onRemember={(picked) => picked.forEach((id) => themeStore.pushRecent(id))}
        />
      ),
    },
    {
      key: 'settings',
      label: strings.account.settings,
      icon: <IconSettings />,
      // Seven tabs in one line, with room to spare: nothing scrolls sideways (ux.md §6, 2026-12-12, evening).
      size: 'xl',
      render: () => <SettingsView start={settingsTab} />,
    },
    { key: HELP, label: strings.topBar.help, icon: <IconHelp />, render: () => null },
    {
      key: 'troubleshooting',
      label: strings.account.troubleshooting,
      icon: <IconBug />,
      render: () => <TroubleshootingView />,
    },
  ];
}
