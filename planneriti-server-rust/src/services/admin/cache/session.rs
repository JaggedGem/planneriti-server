use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::Utc;
use moka::future::Cache;
use secrecy::{ExposeSecret, SecretString};

use crate::{
  common::CacheResult,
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

  pub async fn get_session(&self, token_hash: &SecretString) -> Option<Arc<CachedAdminSession>> {
    let cached = self.sessions.get(token_hash.expose_secret()).await?;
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

    if let Err(error) = self
      .insert_session(token_hash.to_owned(), session.clone())
      .await
    {
      tracing::warn!(
        error = ?error,
        "Failed to refresh the cached admin session"
      );

      self.invalidate_session(token_hash).await;
    }

    Some(Arc::new(CachedAdminSession { session }))
  }

  pub async fn insert_session(
    &self,
    token_hash: SecretString,
    session: AdminSession,
  ) -> CacheResult<()> {
    self
      .sessions
      .insert(
        token_hash.expose_secret().to_string(),
        Arc::new(CachedAdminSession { session }),
      )
      .await;

    Ok(())
  }

  pub async fn invalidate_session(&self, token_hash: &SecretString) {
    self.sessions.invalidate(token_hash.expose_secret()).await;
    // moka applies write operations asynchronously; force them so a revocation
    // is immediately visible to subsequent authentications instead of staying
    // readable from the cache until the housekeeper runs.
    self.sessions.run_pending_tasks().await;
  }
}

#[cfg(test)]
mod tests {
  use chrono::{Duration, SubsecRound};
  use pgtemp::PgTempDB;
  use uuid::Uuid;

  use super::*;
  use crate::{
    common::{connect_fresh, postgres_config_from_pg},
    domain::admin::session::NewAdminSession,
  };

  async fn setup() -> (AdminSessionCache, Database, PgTempDB) {
    let pg = PgTempDB::async_new().await;
    let config = postgres_config_from_pg(&pg, "admin_cache_test");
    let db = connect_fresh(&pg, config).await;
    let cache = AdminSessionCache::new(
      db.clone(),
      SessionPolicy {
        idle_timeout: Duration::minutes(30),
        max_lifetime: Duration::hours(8),
        retention: Duration::days(30),
        last_used_update_interval: Duration::minutes(5),
        max_active_sessions: 3,
      },
    );
    (cache, db, pg)
  }

  fn session(created_ago: Duration, last_used_ago: Duration, token_hash: &str) -> AdminSession {
    let now = Utc::now().trunc_subsecs(6);
    AdminSession {
      id: Uuid::new_v4(),
      username: "admin".into(),
      token_hash: token_hash.into(),
      created_at: now - created_ago,
      last_used_at: now - last_used_ago,
    }
  }

  #[tokio::test]
  async fn expired_entries_are_evicted_for_both_age_and_idle_time() {
    let (cache, _db, _pg) = setup().await;
    for session in [
      session(Duration::hours(9), Duration::zero(), "old"),
      session(Duration::hours(1), Duration::minutes(31), "idle"),
    ] {
      let hash = session.token_hash.clone();
      cache.insert_session(hash.clone(), session).await.unwrap();
      assert!(cache.get_session(&hash).await.is_none());
      assert!(!cache.sessions.contains_key(hash.expose_secret()));
    }
  }

  #[tokio::test]
  async fn stale_cached_sessions_refresh_until_the_database_revokes_them() {
    let (cache, db, _pg) = setup().await;
    let stale = session(Duration::hours(1), Duration::minutes(10), "stale");
    let hash = stale.token_hash.clone();

    db.create(
      NewAdminSession {
        id: stale.id,
        username: stale.username.clone(),
        token_hash: hash.clone(),
        created_at: stale.created_at,
        last_used_at: stale.last_used_at,
      },
      cache.policy(),
    )
    .await
    .unwrap();
    cache
      .insert_session(hash.clone(), stale.clone())
      .await
      .unwrap();

    let refreshed = cache.get_session(&hash).await.unwrap();
    assert_eq!(refreshed.session.id, stale.id);
    assert!(refreshed.session.last_used_at > stale.last_used_at);
    let persisted: chrono::DateTime<Utc> =
      sqlx::query_scalar("SELECT last_used_at FROM admin_sessions WHERE id = $1")
        .bind(stale.id.to_string())
        .fetch_one(&db.0)
        .await
        .unwrap();
    assert!(persisted > stale.last_used_at);

    db.revoke(stale.id).await.unwrap();
    cache.insert_session(hash.clone(), stale).await.unwrap();
    assert!(cache.get_session(&hash).await.is_none());
    assert!(!cache.sessions.contains_key(hash.expose_secret()));
  }

  #[tokio::test]
  async fn a_failed_last_used_write_evicts_the_cached_session() {
    let (cache, db, _pg) = setup().await;
    let stale = session(Duration::hours(1), Duration::minutes(10), "stale");
    let hash = stale.token_hash.clone();
    cache.insert_session(hash.clone(), stale).await.unwrap();
    db.close().await;

    assert!(cache.get_session(&hash).await.is_none());
    assert!(!cache.sessions.contains_key(hash.expose_secret()));
  }
}
