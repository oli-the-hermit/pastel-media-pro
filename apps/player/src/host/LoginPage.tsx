import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Button, Card, CardHeader, ModalForm, PasswordField } from '@pastel-studio/react';
import { strings } from '../strings';
import { logIn } from './host';

/** The page a browser sees before it is signed in: one password, one button. */
export function LoginPage({ onSignedIn }: { onSignedIn: () => void }) {
  const [password, setPassword] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const field = useRef<HTMLInputElement>(null);

  useEffect(() => field.current?.focus(), []);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!password || busy) return;
    setBusy(true);
    setProblem(null);
    const result = await logIn(password);
    if (result === 'ok') return onSignedIn();
    setBusy(false);
    setProblem(strings.signIn[result]);
    // Ready to be typed over.
    field.current?.select();
  };

  return (
    <main className="mp-login">
      <Card as="section" className="mp-login-card">
        <CardHeader title={strings.app.name} subtitle={strings.signIn.lead} />
        <ModalForm onSubmit={(e) => void submit(e)}>
          <PasswordField
            ref={field}
            label={strings.signIn.password}
            autoComplete="current-password"
            value={password}
            onChange={(value) => {
              setPassword(value);
              setProblem(null);
            }}
            error={problem ?? undefined}
          />
          <Button type="submit" variant="primary" block disabled={!password || busy}>
            {strings.signIn.submit}
          </Button>
        </ModalForm>
      </Card>
    </main>
  );
}
