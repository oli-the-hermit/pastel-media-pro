import { useEffect, useState } from 'react';
import { Button, EmptyState, Field, FormActions, FormError, IconRefresh, ModalForm, Notice, PasswordField, Select, Switch } from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { useNotify } from '../shell/notify';
import { SettingsPart } from '../shell/SettingsPart';
import { LookDialog } from './LookDialog';
import { strings } from '../strings';
import { Reading } from './States';
import {
  lookUpMusicNow, lookUpNow, refreshOnline, setAlbumCovers, setKey, setLanguage, setMusic, setMusicPlace, setPlace, useOnline,
  type MusicStatus, type OnlineStatus, type Service,
} from './online';

const LANGUAGES = Object.entries(strings.online.languages).map(([value, label]) => ({ value, label }));

/**
 * One service's key: a small form (the field and Save) while there is none; a line saying that one is saved, with
 * Remove, once there is. The key itself is never shown again: it lives in the system's keychain.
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
      <>
        <Notice
          tone="success"
          actions={
            <Button size="sm" disabled={busy} onClick={() => act(null)}>
              {strings.online.removeKey}
            </Button>
          }
        >
          {words.kept}
        </Notice>
        {error ? <FormError role="alert">{error}</FormError> : undefined}
      </>
    );
  }
  return (
    <ModalForm
      onSubmit={(e) => {
        e.preventDefault();
        if (key.trim()) act(key);
      }}
    >
      <PasswordField
        label={words.label}
        hint={words.hint}
        error={error || undefined}
        value={key}
        onChange={setTyped}
        autoComplete="off"
        labels={{ showPassword: strings.online.showKey, hidePassword: strings.online.hideKey }}
      />
      <FormActions
        dirty={key !== ''}
        onCancel={() => {
          setTyped('');
          setError('');
        }}
        primaryLabel={busy ? strings.online.checking : strings.online.saveKey}
        primaryDisabled={busy || !key.trim()}
      />
    </ModalForm>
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
  return [strings.online.music.matched(m.matched), m.unmatched > 0 ? strings.online.unmatched(m.unmatched) : '', m.artists ? strings.online.music.artists(m.artists) : '', m.waiting > 0 ? strings.online.waiting(m.waiting) : ''].filter(Boolean).join(' · ');
}

/**
 * The "Music" part: "Look up my music" (off at first, no key), and once it is on how far it is, Look up now, the
 * albums and the artists that need a look, and each music folder's own switch. The covers switch stays as it was, under it.
 */
function MusicGroup({ status, failed }: { status: OnlineStatus; failed: (e: unknown) => void }) {
  const [looking, setLooking] = useState<'albums' | 'artists' | null>(null);
  const words = strings.online.music;
  const music = status.music;
  return (
    <SettingsPart title={words.heading}>
      <Switch label={words.lookUp} hint={words.lookUpHint} checked={music.on} onChange={(on) => void setMusic(on).catch(failed)} />
      {music.on ? (
        <>
          <Notice
            tone={music.trouble ? 'warning' : 'neutral'}
            actions={
              <>
                <Button variant="tonal" size="sm" icon={<IconRefresh />} onClick={() => void lookUpMusicNow().catch(failed)}>
                  {strings.online.lookUpNow}
                </Button>
                {music.look > 0 ? (
                  <Button size="sm" onClick={() => setLooking('albums')}>
                    {strings.album.look.open(music.look)}
                  </Button>
                ) : undefined}
                {music.artistLook ? (
                  <Button size="sm" onClick={() => setLooking('artists')}>
                    {strings.artist.look.open(music.artistLook)}
                  </Button>
                ) : undefined}
              </>
            }
          >
            {musicProgress(music)}
          </Notice>
          <LookDialog open={looking === 'albums'} kind="albums" onClose={() => setLooking(null)} />
          <LookDialog open={looking === 'artists'} kind="artists" onClose={() => setLooking(null)} />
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
    </SettingsPart>
  );
}

/**
 * Settings → Online, in three parts. Films and series: what goes online and to whom, the TMDB key that switches it
 * on, how far the lookups are with Look up now, the language and each library folder's own switch. IMDb ratings: the
 * optional OMDb key. Then the music's own part.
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
      <SettingsPart title={strings.online.heading} note={strings.online.privacy}>
        <KeyField service="tmdb" saved={status.tmdbKey} />
        {status.tmdbKey ? (
          <>
            <Notice
              tone={status.trouble ? 'warning' : 'neutral'}
              actions={
                <>
                  <Button variant="tonal" size="sm" icon={<IconRefresh />} onClick={() => void lookUpNow().catch(failed)}>
                    {strings.online.lookUpNow}
                  </Button>
                  {status.look > 0 ? (
                    <Button size="sm" onClick={() => setLooking(true)}>
                      {strings.look.open(status.look)}
                    </Button>
                  ) : undefined}
                </>
              }
            >
              {progress(status)}
            </Notice>
            <LookDialog open={looking} onClose={() => setLooking(false)} />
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
          </>
        ) : undefined}
      </SettingsPart>
      {status.tmdbKey ? (
        <SettingsPart title={strings.online.ratingsHeading}>
          <KeyField service="omdb" saved={status.omdbKey} />
        </SettingsPart>
      ) : undefined}
      <MusicGroup status={status} failed={failed} />
    </div>
  );
}
