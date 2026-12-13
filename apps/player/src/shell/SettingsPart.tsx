import { useId } from 'react';
import { PanelHeader } from '@pastel-studio/react';

interface SettingsPartProps {
  /** What the part is about, in a word or two: "Start", "Folders". */
  title: string;
  /** One small button that belongs to the whole part, at the end of its heading. */
  action?: React.ReactNode;
  /** A sentence under the heading, where the part needs one. */
  note?: React.ReactNode;
  children?: React.ReactNode;
}

/**
 * One part of a settings page: the design system's small heading, then what belongs under it. Every tab of
 * Settings, and About and Troubleshooting, are made of these (ux.md §6).
 */
export function SettingsPart({ title, action, note, children }: SettingsPartProps) {
  const id = useId();
  return (
    <section className="mp-settings-part" aria-labelledby={id}>
      <PanelHeader className="mp-settings-head" title={title} titleId={id} action={action} />
      {note ? <p className="mp-settings-note">{note}</p> : undefined}
      {children}
    </section>
  );
}
