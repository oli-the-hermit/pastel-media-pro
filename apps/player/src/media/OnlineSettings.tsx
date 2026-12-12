import { useEffect, useState } from 'react';
import { Button, EmptyState, Field, IconRefresh, PasswordField, Select, Switch } from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { useNotify } from '../shell/notify';
import { LookDialog } from './LookDialog';
import { strings } from '../strings';
import { Reading } from './States';
import {
  lookUpMusicNow, lookUpNow, refreshOnline, setAlbumCovers, setKey, setLanguage, setMusic, setMusicPlace, setPlace, useOnline,
  type MusicStatus, type OnlineStatus, type Service,
} from './online';

const LANGUAGES = Object.entries(strings.online.languages).map(([value, label]) => ({ value, label }));

/**
 * One service's key: a field and Save while there is none; "A key is saved" and Remove once there is. The key
 * itself is never shown again: it lives in the system's keychain.
 */
function KeyField({ service, saved }: { service: Service; saved: boolean }) {
  const notify = useNotify();
  const words = strings.online[service];
  const [key, setTyped] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const act = (next: string | null) => {
    setBusy(true);
    setError('');
    void setKey(service, next)
      .then(
        () => {
          setTyped('');
          notify(next ? words.saved : words.removed, 'success');
        },
        (e) => setError(String(e).includes('key-refused') ? words.refused : strings.online.failed(String(e))),
      )
      .finally(() => setBusy(false));
  };
  if (saved) {
    return (
      <Field label={words.label} hint={words.hint} group>
        <p className="mp-online-saved">{strings.online.keySaved}</p>
        <div className="mp-add">
          <Button size="sm" disabled={busy} onClick={() => act(null)}>
            {strings.online.removeKey}
          </Button>
        </div>
      </Field>
    );
  }
  return (
    <div className="mp-online-key">
      <PasswordField
        label={words.label}
        hint={words.hint}
        error={error || undefined}
        value={key}
        onChange={setTyped}
        autoComplete="off"
        labels={{ showPassword: strings.online.showKey, hidePassword: strings.online.hideKey }}
      />
      <div className="mp-add">
        <Button variant="primary" size="sm" disabled={busy || !key.trim()} onClick={() => act(key)}>
          {busy ? strings.online.checking : strings.online.saveKey}
        </Button>
      </div>
    </div>
  );
}

function progress(s: OnlineStatus): string {
  if (s.trouble === 'key') return strings.online.troubleKey;
  if (s.trouble === 'offline') return strings.online.troubleOffline;
  if (s.trouble === 'service') return strings.online.troubleService;
  return [strings.online.matched(s.matched), s.unmatched > 0 ? strings.online.unmatched(s.unmatched) : '', s.waiting > 0 ? strings.online.waiting(s.waiting) : ''].filter(Boolean).join(' · ');
}

function musicProgress(m: MusicStatus): string {
  if (m.trouble === 'offline') return strings.online.music.troubleOffline;
  if (m.trouble === 'service') return strings.online.music.troubleService;
  return [strings.online.music.matched(m.matched), m.unmatched > 0 ? strings.online.unmatched(m.unmatched) : '', m.waiting > 0 ? strings.online.waiting(m.waiting) : ''].filter(Boolean).join(' · ');
}

/**
 * The "Music" group: "Look up my music" (off at first, no key), and once it is on how far it is, Look up now, the
 * albums that need a look, and each music folder's own switch. The covers switch stays as it was, under it.
 */
function MusicGroup({ status, failed }: { status: OnlineStatus; failed: (e: unknown) => void }) {
  const [looking, setLooking] = useState(false);
  const words = strings.online.music;
  const music = status.music;
  return (
    <section className="mp-settings-part" aria-labelledby="mp-online-music">
      <h3 id="mp-online-music">{words.heading}</h3>
      <Switch label={words.lookUp} hint={words.lookUpHint} checked={music.on} onChange={(on) => void setMusic(on).catch(failed)} />
      {music.on ? (
        <>
          <Field label={words.progressLabel} group>
            <p className="mp-online-saved">{musicProgress(music)}</p>
            <div className="mp-add">
              <Button variant="tonal" size="sm" icon={<IconRefresh />} onClick={() => void lookUpMusicNow().catch(failed)}>
                {strings.online.lookUpNow}
              </Button>
              {music.look > 0 ? (
                <Button size="sm" onClick={() => setLooking(true)}>
                  {strings.album.look.open(music.look)}
                </Button>
              ) : undefined}
            </div>
            <LookDialog open={looking} kind="albums" onClose={() => setLooking(false)} />
          </Field>
          {music.places.length > 0 ? (
            <Field label={words.foldersLabel} hint={words.foldersHint} group>
              {music.places.map((p) => (
                <Switch key={p.id} label={p.path} checked={p.enabled} onChange={(enabled) => void setMusicPlace(p.id, enabled).catch(failed)} />
              ))}
            </Field>
          ) : undefined}
        </>
      ) : undefined}
      <Switch
        label={strings.online.albumCovers}
        hint={strings.online.albumCoversHint}
        checked={status.albumCovers}
        onChange={(on) => void setAlbumCovers(on).catch(failed)}
      />
    </section>
  );
}

/**
 * Settings → Online: what goes online and to whom, the TMDB key that switches it on, the language, each library
 * folder's own switch, Look up now, and the optional OMDb key for IMDb ratings; then the music's own group.
 */
export function OnlineSettings() {
  const [looking, setLooking] = useState(false);
  const notify = useNotify();
  const status = useOnline();
  // Lookups move on by themselves while this is open.
  const waiting = (status?.waiting ?? 0) + (status?.music?.waiting ?? 0);
  useEffect(() => {
    if (waiting === 0) return;
    const id = window.setInterval(() => void refreshOnline(), 3000);
    return () => window.clearInterval(id);
  }, [waiting]);
  const failed = (e: unknown) => notify(strings.online.failed(String(e)), 'error');
  if (!isDesktop()) return <EmptyState>{strings.online.browserOnly}</EmptyState>;
  if (!status) return <Reading>{strings.online.reading}</Reading>;
  return (
    <div className="mp-settings">
      <p className="mp-online-privacy">{strings.online.privacy}</p>
      <KeyField service="tmdb" saved={status.tmdbKey} />
      {status.tmdbKey ? (
        <>
          <Field label={strings.online.progressLabel} group>
            <p className="mp-online-saved">{progress(status)}</p>
            <div className="mp-add">
              <Button variant="tonal" size="sm" icon={<IconRefresh />} onClick={() => void lookUpNow().catch(failed)}>
                {strings.online.lookUpNow}
              </Button>
              {status.look > 0 ? (
                <Button size="sm" onClick={() => setLooking(true)}>
                  {strings.look.open(status.look)}
                </Button>
              ) : undefined}
            </div>
            <LookDialog open={looking} onClose={() => setLooking(false)} />
          </Field>
          <Field label={strings.online.languageLabel} hint={strings.online.languageHint} htmlFor="mp-online-language">
            <Select
              id="mp-online-language"
              value={status.language}
              options={LANGUAGES.some((l) => l.value === status.language) ? LANGUAGES : [...LANGUAGES, { value: status.language, label: status.language }]}
              onChange={(language) => void setLanguage(language).catch(failed)}
            />
          </Field>
          {status.places.length > 0 ? (
            <Field label={strings.online.foldersLabel} hint={strings.online.foldersHint} group>
              {status.places.map((p) => (
                <Switch key={p.id} label={p.path} checked={p.enabled} onChange={(enabled) => void setPlace(p.id, enabled).catch(failed)} />
              ))}
            </Field>
          ) : undefined}
          <KeyField service="omdb" saved={status.omdbKey} />
        </>
      ) : undefined}
      <MusicGroup status={status} failed={failed} />
    </div>
  );
}
