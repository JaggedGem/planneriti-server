use argon2::{Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version};
use secrecy::{ExposeSecret, SecretString};
use subtle::ConstantTimeEq;

use crate::config::AdminAuthConfig;

pub const MAX_USERNAME_BYTES: usize = 64;
pub const MAX_PASSWORD_BYTES: usize = 128;

/// Argon2id cost parameters, aligned with OWASP's recommended minimum
/// (19 MiB of memory, 2 iterations, 1 lane).
///
/// These are pinned explicitly rather than relying on `Params::default()` so
/// that a future `argon2` upgrade can never silently weaken newly stored
/// hashes. The cost is embedded in every hash string, so hashes written with
/// these values keep verifying even if the constants change later.
const ARGON2_MEMORY_KIB: u32 = 19 * 1024;
const ARGON2_ITERATIONS: u32 = 2;
const ARGON2_PARALLELISM: u32 = 1;

pub struct AdminCredentialsVerifier {
  username: String,
  password_hash: Option<PasswordHash>,
  argon2: Argon2<'static>,
}

impl AdminCredentialsVerifier {
  pub fn new(auth: AdminAuthConfig) -> Self {
    let password_hash = parse_password_hash(&auth.password_hash);
    if password_hash.is_none() {
      tracing::error!(
        "ADMIN_PASSWORD_HASH is invalid or outside the supported Argon2id cost range"
      );
    }

    Self {
      username: auth.username,
      password_hash,
      argon2: Argon2::default(),
    }
  }

  /// Verifies a submitted username and password against the configured admin
  /// credentials.
  ///
  /// Performs password verification for every username when a hash is configured.
  pub fn verify_credentials(&self, username: &str, password: &SecretString) -> bool {
    let username_matches = self.matches_username(username);

    let password_matches = self.password_hash.as_ref().is_some_and(|hash| {
      self
        .argon2
        .verify_password(password.expose_secret().as_bytes(), hash)
        .is_ok()
    });

    username_matches & password_matches
  }

  pub(super) fn matches_username(&self, username: &str) -> bool {
    bool::from(self.username.as_bytes().ct_eq(username.as_bytes()))
  }
}

pub(crate) fn parse_password_hash(secret: &SecretString) -> Option<PasswordHash> {
  let hash: PasswordHash = secret.expose_secret().parse().ok()?;
  let params = Params::try_from(&hash).ok()?;
  let salt = hash.salt.as_ref()?;
  let output = hash.hash.as_ref()?;
  if hash.algorithm.as_str() != "argon2id"
    || hash.version != Some(19)
    || !(ARGON2_MEMORY_KIB..=64 * 1024).contains(&params.m_cost())
    || !(ARGON2_ITERATIONS..=6).contains(&params.t_cost())
    || !(ARGON2_PARALLELISM..=4).contains(&params.p_cost())
    || salt.len() < 16
    || output.len() < 16
  {
    return None;
  }
  Some(hash)
}

/// Hashes an admin password with Argon2id (v1.3).
///
/// A fresh 16-byte salt is drawn from the operating system's cryptographically
/// secure RNG for every call, so identical passwords produce different hashes
/// and cannot be correlated. The returned PHC string embeds the algorithm,
/// version, cost parameters, salt and digest, and is safe to persist verbatim
/// (for example as `ADMIN_PASSWORD_HASH`):
///
/// `$argon2id$v=19$m=19456,t=2,p=1$<salt>$<hash>`
///
/// The password is only exposed to the hasher at this boundary; the caller's
/// `SecretString` is zeroized on drop.
pub fn hash_password(password: &SecretString) -> Result<String, argon2::password_hash::Error> {
  let params = Params::new(
    ARGON2_MEMORY_KIB,
    ARGON2_ITERATIONS,
    ARGON2_PARALLELISM,
    None,
  )?;
  let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);

  let hash = argon2.hash_password(password.expose_secret().as_bytes())?;

  Ok(hash.to_string())
}

#[cfg(test)]
mod tests {
  use super::{AdminCredentialsVerifier, hash_password};
  use crate::config::AdminAuthConfig;

  use secrecy::SecretString;

  const USERNAME: &str = "admin";
  const PASSWORD: &str = "correct horse battery staple";

  fn verifier_for(password: &str) -> AdminCredentialsVerifier {
    let hash = hash_password(&SecretString::from(password)).expect("hashing failed");
    AdminCredentialsVerifier::new(AdminAuthConfig {
      username: USERNAME.to_owned(),
      password_hash: hash.into(),
    })
  }

  fn secret(value: &str) -> SecretString {
    SecretString::from(value)
  }

  #[test]
  fn accepts_correct_credentials() {
    let verifier = verifier_for(PASSWORD);
    assert!(verifier.verify_credentials(USERNAME, &secret(PASSWORD)));
  }

  #[test]
  fn rejects_wrong_password() {
    let verifier = verifier_for(PASSWORD);
    assert!(!verifier.verify_credentials(USERNAME, &secret("wrong password")));
  }

  #[test]
  fn rejects_wrong_username() {
    let verifier = verifier_for(PASSWORD);
    assert!(!verifier.verify_credentials("root", &secret(PASSWORD)));
  }

  #[test]
  fn fails_closed_on_malformed_hash() {
    let verifier = AdminCredentialsVerifier::new(AdminAuthConfig {
      username: USERNAME.to_owned(),
      password_hash: "not-a-phc-hash".into(),
    });
    assert!(!verifier.verify_credentials(USERNAME, &secret(PASSWORD)));
  }

  #[test]
  fn hashes_are_salted_and_unique() {
    let password = secret(PASSWORD);
    assert_ne!(
      hash_password(&password).expect("hashing failed"),
      hash_password(&password).expect("hashing failed")
    );
  }
}
