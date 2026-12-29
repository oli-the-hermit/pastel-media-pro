//! Who is signed in to the host: the password, the sessions, and the wait after wrong passwords. All of it is kept in
//! memory and gone when the host ends (accounts, the next plan, bring what is stored).

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::try_generate_salt;
use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::Duration;

/// A session ends when it was not used for this long.
const UNUSED: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// This many wrong passwords in a row from one address make that address wait.
const TRIES: u32 = 5;
const WAIT: Duration = Duration::from_secs(60);
/// This many wrong passwords within `WAIT`, from all addresses together, make everyone wait until the first of them
/// is that long ago: an address can be made up.
const TRIES_OF_ALL: usize = 20;
/// Past this many addresses, those that need not wait any more are forgotten.
const ADDRESSES: usize = 1000;

/// Whose session it is. Everything the host reads is asked for an account, so that what one may see can be decided
/// where it is read. Only the owner's exists for now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account(pub String);

impl Account {
    pub fn owner() -> Account {
        Account("owner".into())
    }
}

/// The password, as an Argon2id hash.
pub struct Password {
    hash: PasswordHash,
    argon: Argon2<'static>,
    /// One is checked at a time: each check takes 19 MB.
    checking: Mutex<()>,
}

impl Password {
    pub fn new(password: &str) -> Result<Password, String> {
        Password::with(password, Argon2::default())
    }

    pub fn with(password: &str, argon: Argon2<'static>) -> Result<Password, String> {
        let hash = argon.hash_password(password.as_bytes()).map_err(|e| format!("the password could not be hashed: {e}"))?;
        Ok(Password { hash, argon, checking: Mutex::default() })
    }

    pub fn is(&self, sent: &str) -> bool {
        let _one = self.checking.lock().unwrap();
        self.argon.verify_password(sent.as_bytes(), &self.hash).is_ok()
    }
}

struct Session {
    account: Account,
    used: Duration,
}

/// The open sessions, by the digest of their cookie: the cookies themselves are not kept.
#[derive(Default)]
pub struct Sessions(HashMap<[u8; 32], Session>);

fn digest(token: &str) -> [u8; 32] {
    *blake3::hash(token.as_bytes()).as_bytes()
}

impl Sessions {
    /// Opens a session; its cookie, 32 random bytes from the system.
    pub fn open(&mut self, account: Account, now: Duration) -> Result<String, String> {
        self.0.retain(|_, s| now.saturating_sub(s.used) < UNUSED);
        let mut bytes = [0u8; 32];
        for half in bytes.chunks_mut(16) {
            half.copy_from_slice(&try_generate_salt().map_err(|e| format!("the system gave no random bytes: {e}"))?);
        }
        let token = URL_SAFE_NO_PAD.encode(bytes);
        self.0.insert(digest(&token), Session { account, used: now });
        Ok(token)
    }

    /// Whose session a cookie is of; being asked counts as use.
    pub fn of(&mut self, token: &str, now: Duration) -> Option<Account> {
        let key = digest(token);
        let session = self.0.get_mut(&key)?;
        if now.saturating_sub(session.used) >= UNUSED {
            self.0.remove(&key);
            return None;
        }
        session.used = now;
        Some(session.account.clone())
    }

    pub fn close(&mut self, token: &str) {
        self.0.remove(&digest(token));
    }
}

#[derive(Default)]
struct Try {
    wrong: u32,
    until: Option<Duration>,
    last: Duration,
}

/// The wrong passwords.
#[derive(Default)]
pub struct Tries {
    /// Those in a row, by the address they came from.
    by: HashMap<IpAddr, Try>,
    /// When the last ones came, from any address; no more than `TRIES_OF_ALL`.
    all: VecDeque<Duration>,
}

impl Tries {
    /// Whether an address may try a password now. The try is counted as a wrong one before the password is looked
    /// at, so that many sent at once are not all let through; `right` takes the count back. A try that is refused
    /// counts for nothing.
    pub fn may(&mut self, from: IpAddr, now: Duration) -> bool {
        while self.all.front().is_some_and(|at| now.saturating_sub(*at) >= WAIT) {
            self.all.pop_front();
        }
        if self.all.len() >= TRIES_OF_ALL {
            return false;
        }
        // `TRIES_OF_ALL` of them are left at most: no more were let through in that time.
        if self.by.len() >= ADDRESSES {
            self.by.retain(|_, t| now.saturating_sub(t.last) < WAIT);
        }
        let t = self.by.entry(from).or_default();
        match t.until {
            Some(until) if now < until => return false,
            Some(_) => *t = Try::default(),
            None => {}
        }
        t.last = now;
        t.wrong += 1;
        if t.wrong >= TRIES {
            t.until = Some(now + WAIT);
        }
        self.all.push_back(now);
        true
    }

    /// The try just let through had the right password. The wrong ones of other addresses stay counted.
    pub fn right(&mut self, from: IpAddr) {
        self.by.remove(&from);
        self.all.pop_back();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    #[test]
    fn the_password_is_kept_as_an_argon2id_hash_and_only_the_same_one_fits() {
        let kept = Password::new("correct horse").unwrap();
        assert!(kept.hash.to_string().starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
        assert!(kept.is("correct horse") && !kept.is("correct horsE") && !kept.is(""));
    }

    #[test]
    fn a_session_ends_after_thirty_days_without_use_and_use_keeps_it() {
        let mut sessions = Sessions::default();
        let token = sessions.open(Account::owner(), Duration::ZERO).unwrap();
        assert_eq!(URL_SAFE_NO_PAD.decode(&token).unwrap().len(), 32);
        assert_ne!(token, sessions.open(Account::owner(), Duration::ZERO).unwrap());
        assert_eq!(sessions.of(&token, DAY * 29), Some(Account::owner()));
        assert_eq!(sessions.of(&token, DAY * 58), Some(Account::owner()));
        assert_eq!(sessions.of(&token, DAY * 88), None);
        assert_eq!(sessions.of(&token, DAY * 58), None, "it does not come back");
        // The other one was never used: a new session clears it away.
        sessions.open(Account::owner(), DAY * 88).unwrap();
        assert_eq!(sessions.0.len(), 1);
    }

    #[test]
    fn a_right_password_clears_the_count_and_the_addresses_kept_are_limited() {
        let (mut tries, home) = (Tries::default(), IpAddr::from([10, 0, 0, 1]));
        for _ in 0..10 {
            for _ in 0..4 {
                assert!(tries.may(home, Duration::ZERO));
                tries.right(home);
            }
        }
        assert!(tries.by.is_empty() && tries.all.is_empty());
        // As fast as they are let through: 20 a minute.
        for n in 0..2 * ADDRESSES as u32 {
            assert!(tries.may(IpAddr::from(n.to_be_bytes()), Duration::from_secs(3 * u64::from(n))), "{n}");
            assert!(tries.by.len() <= ADDRESSES && tries.all.len() <= TRIES_OF_ALL);
        }
    }

    #[test]
    fn twenty_wrong_passwords_within_a_minute_make_everyone_wait_until_it_has_passed() {
        let (mut tries, at) = (Tries::default(), Duration::from_secs);
        let mut others = (0u32..).map(|n| IpAddr::from(n.to_be_bytes()));
        let mut may = |tries: &mut Tries, now| tries.may(others.next().unwrap(), now);
        // One each second, 0 to 19.
        assert!((0..20).all(|n| may(&mut tries, at(n))));
        assert!((20..60).all(|n| !may(&mut tries, at(n))), "refused, and not counted");
        // The first is a minute ago: one may be tried for each that is.
        assert!(may(&mut tries, at(60)) && !may(&mut tries, at(60)));
        assert!(may(&mut tries, at(61)) && !may(&mut tries, at(61)));
        // A right one takes back its own count only.
        let home = IpAddr::from([10, 0, 0, 1]);
        assert!(tries.may(home, at(62)));
        tries.right(home);
        assert!(may(&mut tries, at(62)) && !may(&mut tries, at(62)));
    }
}
