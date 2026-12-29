import { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from 'react';
import { Failed, Reading } from '../media/States';
import { strings } from '../strings';
import { logOut, onSessionLost, readSession, watchPictures } from './host';
import { LoginPage } from './LoginPage';

type Session = 'asking' | 'in' | 'out' | 'unreachable';

/** Signs this browser out; false when the host could not be told. */
type SignOut = () => Promise<boolean>;

const SignOutContext = createContext<SignOut | undefined>(undefined);

/** How to sign out, inside a signed-in page of the web build; nothing anywhere else. */
export const useSignOut = () => useContext(SignOutContext);

/**
 * Stands before the whole app in the web build: nothing of it is drawn, and nothing is asked of the host but the
 * session, until this browser is signed in.
 */
export function HostGate({ children }: { children: ReactNode }) {
  const [session, setSession] = useState<Session>('asking');

  const ask = useCallback(() => {
    setSession('asking');
    readSession().then(
      (signedIn) => setSession(signedIn ? 'in' : 'out'),
      () => setSession('unreachable'),
    );
  }, []);

  useEffect(ask, [ask]);
  useEffect(() => onSessionLost(() => setSession('out')), []);
  useEffect(() => watchPictures(), []);

  const signOut = useCallback<SignOut>(async () => {
    const done = await logOut();
    if (done) setSession('out');
    return done;
  }, []);

  if (session === 'asking') return <Reading size="page">{strings.signIn.asking}</Reading>;
  if (session === 'unreachable') {
    return (
      <Failed size="page" onRetry={ask}>
        {strings.signIn.unreachable}
      </Failed>
    );
  }
  if (session === 'out') return <LoginPage onSignedIn={() => setSession('in')} />;
  return <SignOutContext.Provider value={signOut}>{children}</SignOutContext.Provider>;
}
