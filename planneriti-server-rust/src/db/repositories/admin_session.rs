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

#[derive(Clone, Debug)]
pub struct SessionPolicy {
  pub idle_timeout: Duration,
  pub max_lifetime: Duration,
  pub retention: Duration,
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
        .bind(Uuid::new_v4().to_string())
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

        let row = query
          .push_bind(token_hash)
          .build_query_as::<AdminSessionRow>()
          .fetch_optional(self)
          .await?;

        let session = match row {
          Some(row) => {
            let now = Utc::now();

            if row.revoked_at.is_none()
              && row.created_at > now - policy.max_lifetime
              && row.last_used_at > now - policy.idle_timeout
            {
              let uuid =
                Uuid::parse_str(&row.id).map_err(|_| DomainError::InvalidAdminSessionId)?;

              let mut updated_last_used_at = false;

              if row.last_used_at <= now - policy.last_used_update_interval {
                let mut update_query =
                  QueryBuilder::<$database>::new("UPDATE admin_sessions SET last_used_at = ");

                update_query
                  .push_bind(now)
                  .push(" WHERE id = ")
                  .push_bind(&row.id)
                  .push(" AND revoked_at IS NULL");

                let result = update_query.build().execute(self).await?;

                if result.rows_affected() == 0 {
                  return Ok(None);
                }

                updated_last_used_at = true;
              }

              Some(AdminSession {
                id: uuid,
                username: row.username,
                token_hash: row.token_hash,
                created_at: row.created_at,
                last_used_at: if updated_last_used_at {
                  now
                } else {
                  row.last_used_at
                },
              })
            } else {
              None
            }
          }

          None => None,
        };

        Ok(session)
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
}
