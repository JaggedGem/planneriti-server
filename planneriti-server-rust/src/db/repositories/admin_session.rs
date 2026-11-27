use chrono::{Duration, Utc};
use sqlx::{Pool, Postgres, QueryBuilder, Sqlite, query};
use uuid::Uuid;

use crate::{
  db::{Database, DatabaseResult, models::admin_session::AdminSessionRow},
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
}

pub trait AdminSessionRepository {
  fn create(&self, session: NewAdminSession) -> impl Future<Output = DatabaseResult<()>> + Send;

  fn find_valid(
    &self,
    token_hash: &str,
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
      async fn create(&self, session: NewAdminSession) -> DatabaseResult<()> {
        query(
          r#"
        INSERT INTO admin_sessions (id, username, token_hash, created_at, last_used_at)
          VALUES ($1, $2, $3, $4, $5)
        "#,
        )
        .bind(session.id.to_string())
        .bind(session.username)
        .bind(session.token_hash)
        .bind(session.created_at)
        .bind(session.last_used_at)
        .execute(self)
        .await?;

        Ok(())
      }

      async fn delete_expired(&self, policy: &SessionPolicy) -> DatabaseResult<()> {
        let mut query = QueryBuilder::<$database>::new(
          r#"
          DELETE FROM admin_sessions
          WHERE revoked_at IS NOT NULL
            AND revoked_at <=
        "#,
        );

        let cutoff = Utc::now() - policy.retention;

        query.push_bind(cutoff).build().execute(self).await?;

        Ok(())
      }

      async fn find_valid(
        &self,
        token_hash: &str,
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
          .push_bind(token_hash)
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
  async fn create(&self, session: NewAdminSession) -> DatabaseResult<()> {
    match self {
      Self::Postgres(pool) => pool.create(session).await,
      Self::SQLite(pool) => pool.create(session).await,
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
    token_hash: &str,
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
