//! The auth file and the checks behind AUTH PLAIN, LOGIN and CRAM-MD5.
//!
//! One entry per line, htpasswd style: `username:hash` or `username:hash:inbox`. The hash is
//! bcrypt (`htpasswd -nB`), or `{PLAIN}` followed by the password. CRAM-MD5 signs a challenge
//! with the password itself, so only `{PLAIN}` entries can use it. Empty lines and lines that
//! start with `#` are skipped. Fields end at `:`, so a `{PLAIN}` password cannot hold one.

use std::collections::HashMap;
use std::fmt;

use hmac::{Hmac, KeyInit as _, Mac as _};
use md5::Md5;

/// The marker of a password stored as it is.
const PLAIN: &str = "{PLAIN}";

/// The entries of an auth file. Its `Debug` output and its errors never show a secret.
pub struct AuthFile {
    entries: HashMap<String, Entry>,
}

struct Entry {
    secret: Secret,
    /// The inbox this user's mail goes to, when it is not named after the user.
    inbox: Option<String>,
}

enum Secret {
    Bcrypt(String),
    Plain(String),
}

/// A line of an auth file that does not parse. Names the line, never its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthFileError {
    pub line: usize,
    pub problem: &'static str,
}

impl fmt::Display for AuthFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.problem)
    }
}

impl std::error::Error for AuthFileError {}

impl fmt::Debug for AuthFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthFile")
            .field("entries", &self.entries.len())
            .finish()
    }
}

/// What a client sent to prove who it is.
pub(crate) enum Attempt {
    /// PLAIN and LOGIN.
    Password { username: String, password: String },
    /// CRAM-MD5: the HMAC-MD5 of the challenge keyed with the password, in hex.
    Cram {
        username: String,
        challenge: String,
        digest: String,
    },
}

impl Attempt {
    pub fn username(&self) -> &str {
        match self {
            Self::Password { username, .. } | Self::Cram { username, .. } => username,
        }
    }
}

impl AuthFile {
    pub fn parse(text: &str) -> Result<Self, AuthFileError> {
        let mut entries = HashMap::new();
        for (index, line) in text.lines().enumerate() {
            let fail = |problem| AuthFileError {
                line: index + 1,
                problem,
            };
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut fields = line.splitn(3, ':');
            let (Some(username), Some(hash)) = (fields.next(), fields.next()) else {
                return Err(fail("expected username:hash or username:hash:inbox"));
            };
            if username.is_empty() {
                return Err(fail("the username is empty"));
            }
            let secret = if let Some(password) = hash.strip_prefix(PLAIN) {
                Secret::Plain(password.to_owned())
            } else if hash.starts_with("$2") {
                hash.parse::<bcrypt::HashParts>()
                    .map_err(|_| fail("the bcrypt hash is malformed"))?;
                Secret::Bcrypt(hash.to_owned())
            } else {
                return Err(fail(
                    "the hash is neither bcrypt (htpasswd -nB) nor {PLAIN}password",
                ));
            };
            let inbox = fields
                .next()
                .map(str::trim)
                .filter(|inbox| !inbox.is_empty())
                .map(str::to_owned);
            let entry = Entry { secret, inbox };
            if entries.insert(username.to_owned(), entry).is_some() {
                return Err(fail("this username appears twice"));
            }
        }
        Ok(Self { entries })
    }

    /// Whether an entry can answer CRAM-MD5.
    pub fn has_plain(&self) -> bool {
        self.entries
            .values()
            .any(|entry| matches!(entry.secret, Secret::Plain(_)))
    }

    /// A file without entries, which refuses everyone.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Checks the attempt. `Some` holds the inbox the entry names, if it names one. A bcrypt
    /// check takes tens of milliseconds, so async callers run this on the blocking pool.
    pub(crate) fn check(&self, attempt: &Attempt) -> Option<Option<String>> {
        let entry = self.entries.get(attempt.username())?;
        let passes = match (attempt, &entry.secret) {
            (Attempt::Password { password, .. }, Secret::Bcrypt(hash)) => {
                bcrypt::verify(password, hash).unwrap_or(false)
            }
            (Attempt::Password { password, .. }, Secret::Plain(expected)) => {
                same(password.as_bytes(), expected.as_bytes())
            }
            (
                Attempt::Cram {
                    challenge, digest, ..
                },
                Secret::Plain(password),
            ) => cram_matches(password, challenge, digest),
            // A hash cannot sign the challenge.
            (Attempt::Cram { .. }, Secret::Bcrypt(_)) => false,
        };
        passes.then(|| entry.inbox.clone())
    }
}

/// Whether `digest` is the hex HMAC-MD5 of `challenge` keyed with `password`.
fn cram_matches(password: &str, challenge: &str, digest: &str) -> bool {
    let Some(digest) = unhex(digest) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Md5>::new_from_slice(password.as_bytes()) else {
        return false;
    };
    mac.update(challenge.as_bytes());
    mac.verify_slice(&digest).is_ok()
}

fn unhex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) || !hex.is_ascii() {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).ok())
        .collect()
}

/// Compares without stopping at the first difference.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |acc, (a, b)| acc | (a ^ b)) == 0
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The CRAM-MD5 response a client computes.
    pub(crate) fn cram_digest(password: &str, challenge: &str) -> String {
        let mut mac = Hmac::<Md5>::new_from_slice(password.as_bytes()).unwrap();
        mac.update(challenge.as_bytes());
        mac.finalize()
            .into_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn password(username: &str, password: &str) -> Attempt {
        Attempt::Password {
            username: username.to_owned(),
            password: password.to_owned(),
        }
    }

    #[test]
    fn entries_check_passwords_and_name_their_inbox() {
        let hash = bcrypt::hash("s3cret", 4).unwrap();
        let file = AuthFile::parse(&format!(
            "# apps\n\nshop:{hash}\nbilling:{hash}:Invoices\nci:{{PLAIN}}pipeline:ci-mail\n"
        ))
        .unwrap();
        assert_eq!(file.check(&password("shop", "s3cret")), Some(None));
        assert_eq!(
            file.check(&password("billing", "s3cret")),
            Some(Some("Invoices".to_owned()))
        );
        assert_eq!(
            file.check(&password("ci", "pipeline")),
            Some(Some("ci-mail".to_owned()))
        );
        assert_eq!(file.check(&password("shop", "wrong")), None);
        assert_eq!(file.check(&password("ci", "pipelin")), None);
        assert_eq!(file.check(&password("nobody", "s3cret")), None);
    }

    #[test]
    fn cram_md5_passes_only_for_plain_entries_with_the_right_digest() {
        // The example of RFC 2195.
        let challenge = "<1896.697170952@postoffice.reston.mci.net>";
        let digest = "b913a602c7eda7a495b4e6e7334d3890";
        assert_eq!(cram_digest("tanstaaftanstaaf", challenge), digest);

        let hash = bcrypt::hash("tanstaaftanstaaf", 4).unwrap();
        let file =
            AuthFile::parse(&format!("tim:{{PLAIN}}tanstaaftanstaaf\nhashed:{hash}\n")).unwrap();
        let cram = |username: &str, digest: &str| Attempt::Cram {
            username: username.to_owned(),
            challenge: challenge.to_owned(),
            digest: digest.to_owned(),
        };
        assert_eq!(file.check(&cram("tim", digest)), Some(None));
        assert_eq!(file.check(&cram("tim", &digest.replace('b', "c"))), None);
        assert_eq!(file.check(&cram("tim", "not hex")), None);
        assert_eq!(file.check(&cram("hashed", digest)), None);
        assert!(file.has_plain());
    }

    #[test]
    fn a_bad_line_is_named_without_its_content() {
        let error = |text: &str| AuthFile::parse(text).unwrap_err().to_string();
        assert_eq!(
            error("shop"),
            "line 1: expected username:hash or username:hash:inbox"
        );
        assert_eq!(
            error("# ok\nshop:hunter2"),
            "line 2: the hash is neither bcrypt (htpasswd -nB) nor {PLAIN}password"
        );
        assert_eq!(
            error("shop:$2y$10$short"),
            "line 1: the bcrypt hash is malformed"
        );
        assert_eq!(
            error("a:{PLAIN}x\na:{PLAIN}y"),
            "line 2: this username appears twice"
        );
        assert_eq!(error(":{PLAIN}x"), "line 1: the username is empty");
    }
}
