import { useEffect, useState } from 'react';
import { Button, EmptyState, Field, PasswordField, Select, Switch } from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { NO_PRIVACY, NSFW_LINES, hideLabel, lockPrivacy, readPrivacy, setPin, setPrivacy, unlockPrivacy, type NsfwLine, type PrivacyChoices } from './privacy';

const p = strings.privacy;
const LINES = NSFW_LINES.map((value) => ({ value, label: p.lines[value] }));
const PIN_LABELS = { showPassword: p.showPin, hidePassword: p.hidePin };

/**
 * Settings → Privacy: what is hidden while someone else looks at the screen. The page is always there and says
 * nothing by itself: with a PIN it shows one field until the PIN is given, and no label's name before that.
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
  /** The same for what needs the PIN in use: a wrong one is said at its field. */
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
    const open = () => pin && withPin(unlockPrivacy(pin));
    return (
      <div className="mp-settings">
        <p className="mp-privacy-note">{p.locked}</p>
        <PasswordField
          label={p.pin}
          value={pin}
          onChange={typePin}
          error={wrong ? p.wrongPin : undefined}
          autoComplete="off"
          labels={PIN_LABELS}
          onKeyDown={(e) => {
            if (e.key === 'Enter') open();
          }}
        />
        <div className="mp-add">
          <Button variant="primary" size="sm" disabled={busy || !pin} onClick={open}>
            {p.unlock}
          </Button>
        </div>
      </div>
    );
  }

  const longEnough = next.length >= 4 && next.length <= 12;
  return (
    <div className="mp-settings">
      <p className="mp-privacy-note">{p.intro}</p>
      <Switch label={p.shown} hint={p.shownHint} checked={choices.shown} disabled={busy} onChange={(shown) => act(setPrivacy({ shown }))} />
      <Switch label={p.hideNsfw} hint={p.hideNsfwHint} checked={choices.hideNsfw} disabled={busy} onChange={(hideNsfw) => act(setPrivacy({ hideNsfw }))} />
      <Field label={p.line} hint={p.lineHint} htmlFor="mp-privacy-line">
        <Select id="mp-privacy-line" value={choices.line} options={LINES} disabled={busy} onChange={(line) => act(setPrivacy({ line: line as NsfwLine }))} />
      </Field>
      <section className="mp-privacy-part" aria-labelledby="mp-privacy-labels">
        <h3 id="mp-privacy-labels">{p.labels}</h3>
        <p className="mp-privacy-note">{choices.labels.length > 0 ? p.labelsHint : p.noLabels}</p>
        {choices.labels.map((l) => (
          <Switch key={l.name} label={l.name} aria-label={p.hideLabel(l.name)} checked={l.hidden} disabled={busy} onChange={(hidden) => act(hideLabel(l.name, hidden))} />
        ))}
      </section>
      <section className="mp-privacy-part" aria-labelledby="mp-privacy-pin">
        <h3 id="mp-privacy-pin">{p.pin}</h3>
        <p className="mp-privacy-note">{p.pinHint}</p>
        {choices.hasPin ? (
          <PasswordField label={p.pinCurrent} value={pin} onChange={typePin} error={wrong ? p.wrongPin : undefined} autoComplete="off" labels={PIN_LABELS} />
        ) : null}
        <PasswordField label={p.pinNew} hint={p.pinRule} value={next} onChange={setNext} autoComplete="off" labels={PIN_LABELS} />
        <div className="mp-add">
          <Button variant="primary" size="sm" disabled={busy || !longEnough || (choices.hasPin && !pin)} onClick={() => withPin(setPin(pin, next), () => notify(p.pinSaved, 'success'))}>
            {choices.hasPin ? p.pinChange : p.pinSet}
          </Button>
          {choices.hasPin ? (
            <>
              <Button size="sm" disabled={busy || !pin} onClick={() => withPin(setPin(pin, ''), () => notify(p.pinRemoved, 'success'))}>
                {p.pinRemove}
              </Button>
              <Button size="sm" disabled={busy} onClick={() => act(lockPrivacy())}>
                {p.lock}
              </Button>
            </>
          ) : null}
        </div>
      </section>
      <p className="mp-privacy-note">{p.limit}</p>
    </div>
  );
}
