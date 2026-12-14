import { useState } from 'react';
import { Button, IconPlay } from '@pastel-studio/react';
import { version } from '../../package.json';
import { strings } from '../strings';
import { SettingsPart } from './SettingsPart';

/** The texts shipped in public/licenses (written by scripts/release/notices.ts). */
const TEXTS = {
  notices: 'licenses/third-party-notices.txt',
  lgpl: 'licenses/LGPL-2.1.txt',
} as const;

type Shown = keyof typeof TEXTS;

/**
 * About, a page of Help: the app's mark, name and version, then the licence, the credits their owners ask for, and
 * the third-party notices with the LGPL text.
 */
export function AboutView() {
  const [shown, setShown] = useState<{ key: Shown; text: string } | null>(null);
  const show = (key: Shown) => {
    if (shown?.key === key) {
      setShown(null);
      return;
    }
    void fetch(TEXTS[key])
      .then((r) => (r.ok ? r.text() : Promise.reject(new Error(String(r.status)))))
      .then(
        (text) => setShown({ key, text }),
        () => setShown({ key, text: strings.about.textMissing }),
      );
  };
  return (
    <div className="mp-settings mp-about">
      <div className="mp-about-head">
        <span className="mp-about-mark" aria-hidden="true">
          <IconPlay size={24} />
        </span>
        <strong className="mp-about-name">{strings.app.name}</strong>
        <span>{strings.about.version(version)}</span>
        <p>{strings.about.description}</p>
      </div>
      <SettingsPart title={strings.about.licenceLabel}>
        <p>{strings.about.licence}</p>
        <p className="mp-about-url">{strings.about.source}</p>
      </SettingsPart>
      <SettingsPart title={strings.about.tmdbLabel}>
        {/* TMDB's own file, as it came (public/tmdb.svg): their terms don't let it be recoloured or reshaped. */}
        <img className="mp-about-tmdb" src="tmdb.svg" alt={strings.about.tmdbLogo} width="123" height="16" />
        <p>{strings.about.tmdb}</p>
      </SettingsPart>
      <SettingsPart title={strings.about.musicLabel}>
        <p>{strings.about.music}</p>
      </SettingsPart>
      <SettingsPart title={strings.about.thirdPartyLabel}>
        <p>{strings.about.libmpv}</p>
        <div className="mp-add">
          <Button variant="tonal" size="sm" aria-expanded={shown?.key === 'notices'} onClick={() => show('notices')}>
            {strings.about.showNotices}
          </Button>
          <Button variant="tonal" size="sm" aria-expanded={shown?.key === 'lgpl'} onClick={() => show('lgpl')}>
            {strings.about.showLgpl}
          </Button>
        </div>
        {shown ? (
          <pre className="mp-about-text" tabIndex={0} aria-label={shown.key === 'notices' ? strings.about.showNotices : strings.about.showLgpl}>
            {shown.text}
          </pre>
        ) : undefined}
      </SettingsPart>
    </div>
  );
}
