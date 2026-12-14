import { useState } from 'react';
import { Button, IconCopy } from '@pastel-studio/react';
import { speedReport } from '../perf';
import { strings } from '../strings';
import { InputTest } from './InputTest';
import { useNotify } from './notify';
import { SettingsPart } from './SettingsPart';

/**
 * Troubleshooting, in the account menu's dialog: the speed report (copied, and shown so it can be selected where
 * copying is not allowed), the test of the keys and the controller, and where to report a problem.
 */
export function TroubleshootingView() {
  const notify = useNotify();
  const [report, setReport] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);
  const copyReport = () =>
    void speedReport().then((text) => {
      setReport(text);
      const copied = navigator.clipboard?.writeText(text) ?? Promise.reject(new Error('no clipboard'));
      copied.then(
        () => notify(strings.speed.copied, 'info'),
        () => notify(strings.speed.copyFailed, 'info'),
      );
    });
  return (
    <div className="mp-settings">
      <SettingsPart
        title={strings.speed.reportLabel}
        note={strings.speed.reportHint}
        action={
          <Button variant="tonal" size="sm" icon={<IconCopy size={14} />} onClick={copyReport}>
            {strings.speed.copy}
          </Button>
        }
      >
        {report !== null ? (
          <pre className="mp-about-text" tabIndex={0} aria-label={strings.speed.copy}>
            {report}
          </pre>
        ) : undefined}
      </SettingsPart>
      <SettingsPart
        title={strings.speed.inputLabel}
        note={strings.speed.inputHint}
        action={
          <Button variant="tonal" size="sm" aria-expanded={testing} onClick={() => setTesting((on) => !on)}>
            {testing ? strings.speed.testStop : strings.speed.test}
          </Button>
        }
      >
        {testing ? <InputTest /> : undefined}
      </SettingsPart>
      <SettingsPart title={strings.help.issuesTitle} note={strings.help.issues} />
    </div>
  );
}
