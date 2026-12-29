import { useEffect, useState, useSyncExternalStore } from 'react';
import { Button, Card, CardHeader, IconCopy, Notice, TextArea } from '@pastel-studio/react';
import { strings } from '../strings';
import { askFormat, FORMATS, type Answer } from './formats';

/** The address that opens the page: typed by hand, there is no menu entry. */
export const FORMATS_HASH = '#formats';

const followHash = (listener: () => void) => {
  window.addEventListener('hashchange', listener);
  return () => window.removeEventListener('hashchange', listener);
};
const atFormats = () => window.location.hash === FORMATS_HASH;

/** Whether the address asks for the format test page; follows the address. */
export const useFormatsAddress = () => useSyncExternalStore(followHash, atFormats);

const words = strings.formats;

function said(answer: Answer): [element: string, source: string, decoding: string] {
  const { decoding } = answer;
  return [
    words.answers[answer.element],
    words.answers[answer.source],
    decoding.can !== 'yes' ? words.answers[decoding.can] : [words.answers.yes, decoding.smooth ? words.answers.smooth : words.answers.notSmooth, ...(decoding.efficient ? [words.answers.efficient] : [])].join(', '),
  ];
}

/** The table as text, with what browser said it: to paste somewhere. */
function asText(answers: Answer[]): string {
  return [
    `${words.browser}: ${navigator.userAgent}`,
    '',
    [words.columns.format, words.columns.element, words.columns.source, words.columns.decoding].join(' | '),
    ...FORMATS.map((format, i) => [`${words.names[format.id]} (${format.type})`, ...said(answers[i]!)].join(' | ')),
  ].join('\n');
}

export function FormatsPage() {
  const [answers, setAnswers] = useState<Answer[] | null>(null);
  const [copied, setCopied] = useState<'yes' | 'no' | null>(null);

  useEffect(() => {
    let alive = true;
    void Promise.all(FORMATS.map(askFormat)).then((all) => alive && setAnswers(all));
    return () => {
      alive = false;
    };
  }, []);

  // Some browsers have no clipboard, or refuse it: the text is then shown, to select by hand.
  const copy = () => {
    if (!answers) return;
    void (async () => navigator.clipboard.writeText(asText(answers)))().then(
      () => setCopied('yes'),
      () => setCopied('no'),
    );
  };

  return (
    <main className="mp-formats">
      <Card as="section" className="mp-formats-card">
        <CardHeader title={words.title} subtitle={words.lead} />
        <div className="mp-formats-table">
          <table aria-label={words.title}>
            <thead>
              <tr>
                <th scope="col">{words.columns.format}</th>
                <th scope="col">{words.columns.element}</th>
                <th scope="col">{words.columns.source}</th>
                <th scope="col">{words.columns.decoding}</th>
              </tr>
            </thead>
            <tbody>
              {FORMATS.map((format, i) => (
                <tr key={format.id}>
                  <th scope="row">{words.names[format.id]}</th>
                  {(answers ? said(answers[i]!) : [words.asking, words.asking, words.asking]).map((answer, column) => (
                    <td key={column}>{answer}</td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <Button variant="primary" icon={<IconCopy />} disabled={!answers} onClick={copy}>
          {words.copy}
        </Button>
        {copied ? <Notice tone={copied === 'yes' ? 'success' : 'warning'} role="status">{copied === 'yes' ? words.copied : words.copyFailed}</Notice> : undefined}
        {copied === 'no' && answers ? <TextArea className="mp-formats-text" aria-label={words.copy} readOnly rows={12} value={asText(answers)} onFocus={(e) => e.currentTarget.select()} /> : undefined}
      </Card>
    </main>
  );
}
