use std::sync::Arc;

use chrono::Utc;
use getrandom::getrandom;
use secrecy::{ExposeSecret, SecretString, zeroize::Zeroize};
use tokio::{sync::Semaphore, task::spawn_blocking};
use uuid::Uuid;

use crate::{
  config::AdminConfig,
  db::{
    Database,
    repositories::admin_session::{AdminSessionRepository, SessionPolicy},
  },
  domain::admin::{
    credentials::AdminCredentials,
    session::{AdminId, AdminLoginResult, AdminSession, NewAdminSession},
  },
  services::admin::{
    credentials::{AdminCredentialsVerifier, MAX_PASSWORD_BYTES, MAX_USERNAME_BYTES},
    error::{AdminAuthServiceError, AdminAuthServiceResult},
  },
};

/// Entropy of a session bearer token, in bytes.
const TOKEN_BYTES: usize = 32;
const MAX_CONCURRENT_PASSWORD_CHECKS: usize = 2;

pub struct AdminAuthService {
  db: Database,
  policy: SessionPolicy,
  credentials_verifier: Arc<AdminCredentialsVerifier>,
  password_checks: Arc<Semaphore>,
}

impl AdminAuthService {
  pub fn new(db: Database, config: AdminConfig) -> Self {
    let policy = SessionPolicy {
      idle_timeout: config.session.idle_timeout,
      max_lifetime: config.session.max_lifetime,
      retention: config.session.retention,
      last_used_update_interval: config.session.last_used_update_interval,
      max_active_sessions: config.session.max_active_sessions,
    };

    Self {
      db,
      policy,
      credentials_verifier: Arc::new(AdminCredentialsVerifier::new(config.auth)),
      password_checks: Arc::new(Semaphore::new(MAX_CONCURRENT_PASSWORD_CHECKS)),
    }
  }

  fn hash_token(token: &SecretString) -> String {
    blake3::hash(token.expose_secret().as_bytes())
      .to_hex()
      .to_string()
  }

  fn generate_token() -> AdminAuthServiceResult<SecretString> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom(&mut bytes).map_err(AdminAuthServiceError::TokenGeneration)?;

    let token = SecretString::from(hex::encode(bytes));
    // Best-effort scrub of the raw entropy from the stack.
    bytes.zeroize();

    Ok(token)
  }

  pub async fn login(
    &self,
    credentials: AdminCredentials,
  ) -> AdminAuthServiceResult<AdminLoginResult> {
    let AdminCredentials { username, password } = credentials;
    if username.is_empty()
      || username.len() > MAX_USERNAME_BYTES
      || password.expose_secret().is_empty()
      || password.expose_secret().len() > MAX_PASSWORD_BYTES
    {
      return Err(AdminAuthServiceError::InvalidCredentials);
    }

    let permit = self
      .password_checks
      .clone()
      .try_acquire_owned()
      .map_err(|_| AdminAuthServiceError::PasswordChecksBusy)?;
    let verifier = self.credentials_verifier.clone();
    let (username, verified) = spawn_blocking(move || {
      // Hold the permit until Argon2 finishes, even if the HTTP request is cancelled.
      let _permit = permit;
      let verified = verifier.verify_credentials(&username, &password);
      (username, verified)
    })
    .await
    .map_err(AdminAuthServiceError::PasswordCheckFailed)?;

    if !verified {
      return Err(AdminAuthServiceError::InvalidCredentials);
    }

    let token = Self::generate_token()?;
    let token_hash: SecretString = Self::hash_token(&token).into();
    let now = Utc::now();
    let session = AdminSession {
      id: AdminId(Uuid::new_v4()),
      username,
      token_hash: token_hash.clone(),
      created_at: now,
      last_used_at: now,
    };

    self
      .db
      .create(
        NewAdminSession {
          id: session.id,
          username: session.username.clone(),
          token_hash,
          created_at: now,
          last_used_at: now,
        },
        &self.policy,
      )
      .await?;

    Ok(AdminLoginResult { session, token })
  }

  pub async fn authenticate(&self, token: &SecretString) -> AdminAuthServiceResult<AdminSession> {
    let raw_token = token.expose_secret();
    if raw_token.len() != TOKEN_BYTES * 2 || !raw_token.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
      return Err(AdminAuthServiceError::InvalidToken);
    }

    let token_hash = Self::hash_token(token).into();
    let session = self
      .db
      .find_valid(&token_hash, &self.policy)
      .await?
      .filter(|session| {
        self
          .credentials_verifier
          .matches_username(&session.username)
      })
      .ok_or(AdminAuthServiceError::InvalidToken)?;
    Ok(session)
  }

  pub async fn logout(&self, token_hash: &SecretString) -> AdminAuthServiceResult<()> {
    Ok(self.db.revoke_by_token_hash(token_hash).await?)
  }
}
