use chrono::{Duration, Utc};
use secrecy::{ExposeSecret, SecretString};
use sqlx::{Pool, Postgres, QueryBuilder, Sqlite};
use uuid::Uuid;

use crate::{
  db::{
    Database, DatabaseResult,
    models::admin_session::{AdminSessionRow, AdminSessionTruncatedRow},
  },
  domain::{
    admin::session::{AdminSession, NewAdminSession},
    error::DomainError,
  },
};

/// Session lifetime policy shared by the repository and the in-memory cache.
#[derive(Clone, Debug)]
pub struct SessionPolicy {
  /// Maximum idle gap before a session is considered expired.
  pub idle_timeout: Duration,
  /// Absolute maximum session age, regardless of activity.
  pub max_lifetime: Duration,
  /// How long revoked sessions are retained before `delete_expired` purges them.
  pub retention: Duration,
  /// Minimum interval between `last_used_at` write-backs for a session.
  pub last_used_update_interval: Duration,

  pub max_active_sessions: i64,
}

pub trait AdminSessionRepository {
  fn create(
    &self,
    session: NewAdminSession,
    policy: &SessionPolicy,
  ) -> impl Future<Output = DatabaseResult<Vec<SecretString>>> + Send;

  fn find_valid(
    &self,
    token_hash: &SecretString,
    policy: &SessionPolicy,
  ) -> impl Future<Output = DatabaseResult<Option<AdminSession>>> + Send;

  fn revoke(&self, session_id: Uuid) -> impl Future<Output = DatabaseResult<()>> + Send;

  fn delete_expired(
    &self,
    policy: &SessionPolicy,
  ) -> impl Future<Output = DatabaseResult<()>> + Send;

  fn update_last_used_at(&self, id: &str) -> impl Future<Output = DatabaseResult<u64>> + Send;
}

macro_rules! impl_admin_session_repository {
  ($database:ty) => {
    impl AdminSessionRepository for Pool<$database> {
      async fn create(
        &self,
        session: NewAdminSession,
        policy: &SessionPolicy,
      ) -> DatabaseResult<Vec<SecretString>> {
        let mut tx = self.begin().await?;

        let now = Utc::now();

        let mut select_query = QueryBuilder::<$database>::new(
          r#"
        WITH ranked_sessions AS (
          SELECT
            id,
            token_hash,
            ROW_NUMBER() OVER (
                ORDER BY last_used_at ASC, created_at ASC, id ASC
            ) AS rn,
            COUNT(*) OVER () AS total
          FROM admin_sessions
          WHERE username =
        "#,
        );

        select_query
          .push_bind(&session.username)
          .push(" AND revoked_at IS NULL AND created_at > ")
          .push_bind(now - policy.max_lifetime)
          .push(" AND last_used_at > ")
          .push_bind(now - policy.idle_timeout)
          .push(
            r#"
        )
        SELECT id, token_hash
        FROM ranked_sessions
        WHERE total >=
        "#,
          )
          .push_bind(policy.max_active_sessions)
          .push(" AND rn <= total - ")
          .push_bind(policy.max_active_sessions)
          .push(" + 1 ORDER BY rn");

        let extra_sessions: Vec<AdminSessionTruncatedRow> =
          select_query.build_query_as().fetch_all(&mut *tx).await?;

        if !extra_sessions.is_empty() {
          let mut revoke_query =
            QueryBuilder::<$database>::new("UPDATE admin_sessions SET revoked_at = ");

          revoke_query.push_bind(now).push(" WHERE id IN (");

          let mut separated = revoke_query.separated(", ");

          for revoked in &extra_sessions {
            separated.push_bind(&revoked.id);
          }

          separated.push_unseparated(")");

          revoke_query.build().execute(&mut *tx).await?;
        }

        let mut insert_query = QueryBuilder::<$database>::new(
          r#"
        INSERT INTO admin_sessions (
            id,
            username,
            token_hash,
            created_at,
            last_used_at
        ) VALUES (
        "#,
        );

        insert_query
          .separated(", ")
          .push_bind(session.id.to_string())
          .push_bind(session.username)
          .push_bind(session.token_hash.expose_secret())
          .push_bind(session.created_at)
          .push_bind(session.last_used_at)
          .push_unseparated(")");

        insert_query.build().execute(&mut *tx).await?;

        tx.commit().await?;

        Ok(
          extra_sessions
            .into_iter()
            .map(|revoked| SecretString::from(revoked.token_hash))
            .collect(),
        )
      }

      async fn delete_expired(&self, policy: &SessionPolicy) -> DatabaseResult<()> {
        let now = Utc::now();
        let lifetime_cutoff = now - policy.max_lifetime;
        let idle_cutoff = now - policy.idle_timeout;
        let retention_cutoff = now - policy.retention;

        // Find every session that has expired (by absolute lifetime or idle
        // timeout) but has not been revoked yet. Timestamp arithmetic is done
        // in Rust so the statement stays portable across Postgres and SQLite.
        let expired: Vec<AdminSessionRow> = QueryBuilder::<$database>::new(
          "SELECT id, username, token_hash, created_at, last_used_at, revoked_at
          FROM admin_sessions
          WHERE revoked_at IS NULL AND (created_at <= ",
        )
        .push_bind(lifetime_cutoff)
        .push(" OR last_used_at <= ")
        .push_bind(idle_cutoff)
        .push(")")
        .build_query_as::<AdminSessionRow>()
        .fetch_all(self)
        .await?;

        // Backdate revoked_at to when each session actually expired, so they
        // are excluded from active-session accounting and validity checks
        // immediately. Re-check revoked_at IS NULL to survive concurrent runs.
        for row in expired {
          let revoked_at = if row.created_at <= lifetime_cutoff {
            row.created_at + policy.max_lifetime
          } else {
            row.last_used_at + policy.idle_timeout
          };

          QueryBuilder::<$database>::new("UPDATE admin_sessions SET revoked_at = ")
            .push_bind(revoked_at)
            .push(" WHERE id = ")
            .push_bind(&row.id)
            .push(" AND revoked_at IS NULL")
            .build()
            .execute(self)
            .await?;
        }

        // Hard-delete sessions whose revocation is past the retention window.
        QueryBuilder::<$database>::new(
          "DELETE FROM admin_sessions WHERE revoked_at IS NOT NULL AND revoked_at <= ",
        )
        .push_bind(retention_cutoff)
        .build()
        .execute(self)
        .await?;

        Ok(())
      }

      async fn find_valid(
        &self,
        token_hash: &SecretString,
        policy: &SessionPolicy,
      ) -> DatabaseResult<Option<AdminSession>> {
        let mut query = QueryBuilder::<$database>::new(
          r#"
          SELECT id, username, token_hash, created_at, last_used_at, revoked_at
          FROM admin_sessions
          WHERE token_hash =
        "#,
        );

        let Some(row) = query
          .push_bind(token_hash.expose_secret())
          .build_query_as::<AdminSessionRow>()
          .fetch_optional(self)
          .await?
        else {
          return Ok(None);
        };

        let now = Utc::now();

        if row.revoked_at.is_some()
          || row.created_at <= now - policy.max_lifetime
          || row.last_used_at <= now - policy.idle_timeout
        {
          return Ok(None);
        }

        let id = Uuid::parse_str(&row.id).map_err(|_| DomainError::InvalidAdminSessionId)?;

        let mut last_used_at = row.last_used_at;

        // Throttle writes: only advance `last_used_at` once per interval. A
        // zero-row update means the session was revoked concurrently.
        if last_used_at <= now - policy.last_used_update_interval {
          if self.update_last_used_at(&row.id).await? == 0 {
            return Ok(None);
          }

          last_used_at = now;
        }

        Ok(Some(AdminSession {
          id,
          username: row.username,
          token_hash: row.token_hash.into(),
          created_at: row.created_at,
          last_used_at,
        }))
      }

      async fn revoke(&self, session_id: Uuid) -> DatabaseResult<()> {
        let mut query = QueryBuilder::<$database>::new(
          r#"
          UPDATE admin_sessions
          SET revoked_at =
        "#,
        );

        query
          .push_bind(Utc::now())
          .push(" WHERE id = ")
          .push_bind(session_id.to_string())
          .push(" AND revoked_at IS NULL")
          .build()
          .execute(self)
          .await?;

        Ok(())
      }

      async fn update_last_used_at(&self, id: &str) -> DatabaseResult<u64> {
        let mut query = QueryBuilder::<$database>::new("UPDATE admin_sessions SET last_used_at = ");

        let now = Utc::now();

        query
          .push_bind(now)
          .push(" WHERE id = ")
          .push_bind(id)
          .push(" AND revoked_at IS NULL");

        let result = query.build().execute(self).await?;

        Ok(result.rows_affected())
      }
    }
  };
}

impl_admin_session_repository!(Postgres);
impl_admin_session_repository!(Sqlite);

impl AdminSessionRepository for Database {
  async fn create(
    &self,
    session: NewAdminSession,
    policy: &SessionPolicy,
  ) -> DatabaseResult<Vec<SecretString>> {
    match self {
      Self::Postgres(pool) => pool.create(session, policy).await,
      Self::SQLite(pool) => pool.create(session, policy).await,
    }
  }

  async fn delete_expired(&self, policy: &SessionPolicy) -> DatabaseResult<()> {
    match self {
      Self::Postgres(pool) => pool.delete_expired(policy).await,
      Self::SQLite(pool) => pool.delete_expired(policy).await,
    }
  }

  async fn find_valid(
    &self,
    token_hash: &SecretString,
    policy: &SessionPolicy,
  ) -> DatabaseResult<Option<AdminSession>> {
    match self {
      Self::Postgres(pool) => pool.find_valid(token_hash, policy).await,
      Self::SQLite(pool) => pool.find_valid(token_hash, policy).await,
    }
  }

  async fn revoke(&self, session_id: Uuid) -> DatabaseResult<()> {
    match self {
      Self::Postgres(pool) => pool.revoke(session_id).await,
      Self::SQLite(pool) => pool.revoke(session_id).await,
    }
  }

  async fn update_last_used_at(&self, id: &str) -> DatabaseResult<u64> {
    match self {
      Self::Postgres(pool) => pool.update_last_used_at(id).await,
      Self::SQLite(pool) => pool.update_last_used_at(id).await,
    }
  }
}
