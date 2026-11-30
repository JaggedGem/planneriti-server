use chrono::Utc;
use getrandom::getrandom;
use secrecy::{ExposeSecret, SecretString, zeroize::Zeroize};
use uuid::Uuid;

use crate::{
  config::AdminConfig,
  db::{
    Database,
    repositories::admin_session::{AdminSessionRepository, SessionPolicy},
  },
  domain::admin::{
    credentials::AdminCredentials,
    session::{AdminLoginResult, AdminSession, NewAdminSession},
  },
  services::admin::{
    cache::AdminSessionCache,
    credentials::AdminCredentialsVerifier,
    error::{AdminAuthServiceError, AdminAuthServiceResult},
  },
};

/// Entropy of a session bearer token, in bytes.
const TOKEN_BYTES: usize = 32;

pub struct AdminAuthService {
  db: Database,
  cache: AdminSessionCache,
  credentials_verifier: AdminCredentialsVerifier,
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
      db: db.clone(),
      cache: AdminSessionCache::new(db, policy),
      credentials_verifier: AdminCredentialsVerifier::new(config.auth),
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

  async fn cache_session(
    &self,
    token_hash: SecretString,
    session: AdminSession,
  ) -> AdminAuthServiceResult<()> {
    self
      .cache
      .insert_session(token_hash, session)
      .await
      .map_err(AdminAuthServiceError::from)
  }

  pub async fn login(
    &self,
    credentials: AdminCredentials,
  ) -> AdminAuthServiceResult<AdminLoginResult> {
    if !self
      .credentials_verifier
      .verify_credentials(&credentials.username, &credentials.password)
    {
      return Err(AdminAuthServiceError::InvalidCredentials);
    }

    let token = Self::generate_token()?;
    let token_hash: SecretString = Self::hash_token(&token).into();
    let now = Utc::now();
    let session = AdminSession {
      id: Uuid::new_v4(),
      username: credentials.username,
      token_hash: token_hash.clone(),
      created_at: now,
      last_used_at: now,
    };

    let revoked = self
      .db
      .create(
        NewAdminSession {
          id: session.id,
          username: session.username.clone(),
          token_hash: token_hash.clone(),
          created_at: now,
          last_used_at: now,
        },
        self.cache.policy(),
      )
      .await?;

    for token_hash in revoked {
      self.cache.invalidate_session(&token_hash).await;
    }

    if let Err(error) = self.cache_session(token_hash, session.clone()).await {
      tracing::error!(
        error = ?error,
        "Failed to cache the newly created admin session"
      );
    }

    Ok(AdminLoginResult { session, token })
  }

  pub async fn authenticate(&self, token: &SecretString) -> AdminAuthServiceResult<AdminSession> {
    let token_hash: SecretString = Self::hash_token(token).into();

    if let Some(cached) = self.cache.get_session(&token_hash).await {
      return Ok(cached.session.clone());
    }

    let session = self
      .db
      .find_valid(&token_hash, self.cache.policy())
      .await?
      .ok_or(AdminAuthServiceError::InvalidToken)?;

    if let Err(error) = self.cache_session(token_hash, session.clone()).await {
      tracing::error!(
        error = ?error,
        "Failed to cache the authenticated admin session"
      );
    }

    Ok(session)
  }

  pub async fn logout(&self, token_hash: &SecretString) -> AdminAuthServiceResult<()> {
    let session = match self.cache.get_session(token_hash).await {
      Some(cached) => Some(cached.session.clone()),
      None => self.db.find_valid(token_hash, self.cache.policy()).await?,
    };

    let Some(session) = session else {
      return Ok(());
    };

    // Revoke before invalidating the cache: a concurrent `authenticate` must not
    // be able to re-cache a session that is already revoked in the database.
    self.db.revoke(session.id).await?;
    self.cache.invalidate_session(token_hash).await;

    Ok(())
  }
}
