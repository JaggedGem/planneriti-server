use std::sync::Arc;
use std::time::Duration as StdDuration;

use axum_extra::headers::ETag;
use chrono::Utc;
use moka::future::Cache;

use crate::{
  common::{CacheResult, generate_etag},
  db::{
    Database,
    repositories::admin_session::{AdminSessionRepository, SessionPolicy},
  },
  domain::admin::session::AdminSession,
};

/// Max number of concurrently cached admin sessions.
const SESSION_CACHE_CAPACITY: u64 = 256;

/// Fallback cache TTL used only if the configured interval is not representable
/// as a `std::time::Duration` (negative or overflowing). Validation rejects such
/// values, so this is defensive.
const FALLBACK_TTL: StdDuration = StdDuration::from_secs(60);

pub struct CachedAdminSession {
  pub session: AdminSession,
  pub etag: ETag,
}

#[derive(Clone)]
pub struct AdminSessionCache {
  db: Database,
  policy: SessionPolicy,
  sessions: Cache<String, Arc<CachedAdminSession>>,
}

impl AdminSessionCache {
  pub fn new(db: Database, policy: SessionPolicy) -> Self {
    // Entries are revalidated against the database at most one
    // `last_used_update_interval` after they are written. This bounds how long a
    // session revoked by another instance can still be accepted here.
    let ttl = policy
      .last_used_update_interval
      .to_std()
      .unwrap_or(FALLBACK_TTL);

    Self {
      db,
      policy,
      sessions: Cache::builder()
        .max_capacity(SESSION_CACHE_CAPACITY)
        .time_to_live(ttl)
        .build(),
    }
  }

  pub fn policy(&self) -> &SessionPolicy {
    &self.policy
  }

  pub async fn get_session(&self, token_hash: &str) -> Option<Arc<CachedAdminSession>> {
    let cached = self.sessions.get(token_hash).await?;
    let now = Utc::now();

    let expired = cached.session.created_at <= now - self.policy.max_lifetime
      || cached.session.last_used_at <= now - self.policy.idle_timeout;

    if expired {
      self.invalidate_session(token_hash).await;
      return None;
    }

    if cached.session.last_used_at > now - self.policy.last_used_update_interval {
      return Some(cached);
    }

    // The session is due for a `last_used_at` refresh. A zero-row update means
    // it was revoked concurrently; a database error fails closed.
    let mut session = cached.session.clone();

    match self.db.update_last_used_at(&session.id.to_string()).await {
      Ok(0) => {
        self.invalidate_session(token_hash).await;
        return None;
      }
      Ok(_) => session.last_used_at = now,
      Err(error) => {
        tracing::warn!(
          error = ?error,
          "Failed to update the last used at of the admin session"
        );

        self.invalidate_session(token_hash).await;
        return None;
      }
    }

    let etag = match self
      .insert_session(token_hash.to_owned(), session.clone())
      .await
    {
      Ok(etag) => etag,
      Err(error) => {
        tracing::warn!(
          error = ?error,
          "Failed to refresh the cached admin session"
        );

        self.invalidate_session(token_hash).await;
        return None;
      }
    };

    Some(Arc::new(CachedAdminSession { session, etag }))
  }

  pub async fn insert_session(
    &self,
    token_hash: String,
    session: AdminSession,
  ) -> CacheResult<ETag> {
    let etag = generate_etag(&session)?;

    self
      .sessions
      .insert(
        token_hash,
        Arc::new(CachedAdminSession {
          session,
          etag: etag.clone(),
        }),
      )
      .await;

    Ok(etag)
  }

  pub async fn invalidate_session(&self, token_hash: &str) {
    self.sessions.invalidate(token_hash).await;
  }
}
