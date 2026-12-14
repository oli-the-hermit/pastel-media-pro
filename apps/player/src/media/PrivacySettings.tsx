import { useEffect, useState } from 'react';
import { Button, EmptyState, Field, FormActions, ModalForm, PasswordField, Select, Switch } from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { useNotify } from '../shell/notify';
import { SettingsPart } from '../shell/SettingsPart';
import { strings } from '../strings';
import { NO_PRIVACY, NSFW_LINES, hideLabel, lockPrivacy, readPrivacy, setPin, setPrivacy, unlockPrivacy, type NsfwLine, type PrivacyChoices } from './privacy';

const p = strings.privacy;
const LINES = NSFW_LINES.map((value) => ({ value, label: p.lines[value] }));
const PIN_LABELS = { showPassword: p.showPin, hidePassword: p.hidePin };

/**
 * Settings → Privacy: what is hidden while someone else looks at the screen, in three parts (hidden titles, labels,
 * the PIN). The page is always there and says nothing by itself: with a PIN it shows one small form until the PIN is
 * given, and no label's name before that.
 */
export function PrivacySettings() {
  const notify = useNotify();
  const [choices, setChoices] = useState<PrivacyChoices | null>(null);
  const [busy, setBusy] = useState(false);
  // The PIN in use (to open the page, to change or remove it), and a new one.
  const [pin, setTypedPin] = useState('');
  const [next, setNext] = useState('');
  const [wrong, setWrong] = useState(false);

  useEffect(() => {
    let alive = true;
    readPrivacy().then(
      (c) => alive && setChoices(c),
      () => alive && setChoices(NO_PRIVACY),
    );
    return () => {
      alive = false;
    };
  }, []);

  if (!isDesktop()) return <EmptyState>{p.desktopOnly}</EmptyState>;
  if (!choices) return null;

  const failed = (e: unknown) => notify(p.failed(String(e)), 'error');
  /** Keeps a change, and shows what is kept now. */
  const act = (work: Promise<PrivacyChoices>, then?: () => void) => {
    setBusy(true);
    work
      .then((c) => {
        setChoices(c);
        then?.();
      }, failed)
      .finally(() => setBusy(false));
  };
  /** The same for what needs the PIN in use: a wrong one is said at its field, and what was typed is forgotten. */
  const withPin = (work: Promise<PrivacyChoices>, then?: () => void) => {
    setBusy(true);
    work
      .then(
        (c) => {
          setChoices(c);
          setTypedPin('');
          setNext('');
          setWrong(false);
          then?.();
        },
        (e) => (String(e).includes('wrong PIN') ? setWrong(true) : failed(e)),
      )
      .finally(() => setBusy(false));
  };
  const typePin = (value: string) => {
    setTypedPin(value);
    setWrong(false);
  };

  if (choices.locked) {
    return (
      <ModalForm
        onSubmit={(e) => {
          e.preventDefault();
          if (pin && !busy) withPin(unlockPrivacy(pin));
        }}
      >
        <p className="mp-settings-note">{p.locked}</p>
        <PasswordField label={p.pin} value={pin} onChange={typePin} error={wrong ? p.wrongPin : undefined} autoComplete="off" labels={PIN_LABELS} />
        <FormActions dirty={pin !== ''} onCancel={() => typePin('')} primaryLabel={p.unlock} primaryDisabled={busy || !pin} />
      </ModalForm>
    );
  }

  const longEnough = next.length >= 4 && next.length <= 12;
  const canSetPin = !busy && longEnough && (!choices.hasPin || pin !== '');
  return (
    <div className="mp-settings">
      <SettingsPart title={p.part} note={p.intro}>
        <Switch label={p.shown} hint={p.shownHint} checked={choices.shown} disabled={busy} onChange={(shown) => act(setPrivacy({ shown }))} />
        <Switch label={p.hideNsfw} hint={p.hideNsfwHint} checked={choices.hideNsfw} disabled={busy} onChange={(hideNsfw) => act(setPrivacy({ hideNsfw }))} />
        <Field label={p.line} hint={p.lineHint} htmlFor="mp-privacy-line">
          <Select id="mp-privacy-line" value={choices.line} options={LINES} disabled={busy} onChange={(line) => act(setPrivacy({ line: line as NsfwLine }))} />
        </Field>
        <p className="mp-settings-note">{p.limit}</p>
      </SettingsPart>
      <SettingsPart title={p.labels} note={choices.labels.length > 0 ? p.labelsHint : p.noLabels}>
        {choices.labels.map((l) => (
          <Switch key={l.name} label={l.name} aria-label={p.hideLabel(l.name)} checked={l.hidden} disabled={busy} onChange={(hidden) => act(hideLabel(l.name, hidden))} />
        ))}
      </SettingsPart>
      <SettingsPart title={p.pin} note={p.pinHint}>
        {/* One form: the PIN in use where there is one, the new one, and at its foot what can be done with them. */}
        <ModalForm
          onSubmit={(e) => {
            e.preventDefault();
            if (canSetPin) withPin(setPin(pin, next), () => notify(p.pinSaved, 'success'));
          }}
        >
          {choices.hasPin ? (
            <PasswordField label={p.pinCurrent} value={pin} onChange={typePin} error={wrong ? p.wrongPin : undefined} autoComplete="off" labels={PIN_LABELS} />
          ) : null}
          <PasswordField label={p.pinNew} hint={p.pinRule} value={next} onChange={setNext} autoComplete="off" labels={PIN_LABELS} />
          <FormActions
            dirty={pin !== '' || next !== ''}
            onCancel={() => {
              typePin('');
              setNext('');
            }}
            primaryLabel={choices.hasPin ? p.pinChange : p.pinSet}
            primaryDisabled={!canSetPin}
            leading={
              choices.hasPin ? (
                <>
                  <Button disabled={busy || !pin} onClick={() => withPin(setPin(pin, ''), () => notify(p.pinRemoved, 'success'))}>
                    {p.pinRemove}
                  </Button>
                  {/* withPin, so that a PIN typed here is not left in the field of the page that is shut */}
                  <Button disabled={busy} onClick={() => withPin(lockPrivacy())}>
                    {p.lock}
                  </Button>
                </>
              ) : undefined
            }
          />
        </ModalForm>
      </SettingsPart>
    </div>
  );
}
