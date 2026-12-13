import { AppearancePanel, EmptyState, IconBug, IconPalette, IconSettings, IconUser, type AccountView } from '@pastel-studio/react';
import { strings } from '../strings';
import { themeStore, type useAppearance } from '../theme';
import { SettingsView } from './SettingsView';
import { TroubleshootingView } from './TroubleshootingView';

type Appearance = ReturnType<typeof useAppearance>;

/** The account menu's views: Profile, Appearance (the shared one), Settings and Troubleshooting. About is a page of Help. */
export function accountViews({ mode, setMode, accent, setAccent }: Appearance): AccountView[] {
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
      render: () => <SettingsView />,
    },
    {
      key: 'troubleshooting',
      label: strings.account.troubleshooting,
      icon: <IconBug />,
      render: () => <TroubleshootingView />,
    },
  ];
}
