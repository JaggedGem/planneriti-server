use chrono::{Duration, Utc};
use secrecy::{ExposeSecret, SecretString};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use crate::{
  db::{
    Database, DatabaseResult,
    models::admin_session::{AdminSessionRow, AdminSessionTruncatedRow, ExpiredAdminSessionRow},
  },
  domain::{
    admin::session::{AdminId, AdminSession, NewAdminSession},
    error::DomainError,
  },
};

const SESSION_CLEANUP_BATCH_SIZE: i64 = 200;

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

  fn revoke_by_token_hash(
    &self,
    token_hash: &SecretString,
  ) -> impl Future<Output = DatabaseResult<()>> + Send;

  fn delete_expired(
    &self,
    policy: &SessionPolicy,
  ) -> impl Future<Output = DatabaseResult<()>> + Send;
}

impl AdminSessionRepository for Database {
  async fn create(
    &self,
    session: NewAdminSession,
    policy: &SessionPolicy,
  ) -> DatabaseResult<Vec<SecretString>> {
    if policy.max_active_sessions < 1 {
      return Err(crate::db::DatabaseError::InvalidConfiguration);
    }
    let mut tx = self.0.begin().await?;

    // Serialize the cap check and insert for this account across every replica.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
      .bind(&session.username)
      .execute(&mut *tx)
      .await?;
    let now = Utc::now();

    let mut select_query = QueryBuilder::<Postgres>::new(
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
        QueryBuilder::<Postgres>::new("UPDATE admin_sessions SET revoked_at = ");

      revoke_query.push_bind(now).push(" WHERE id IN (");

      let mut separated = revoke_query.separated(", ");

      for revoked in &extra_sessions {
        separated.push_bind(&revoked.id);
      }

      separated.push_unseparated(")");

      revoke_query.build().execute(&mut *tx).await?;
    }

    let mut insert_query = QueryBuilder::<Postgres>::new(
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
      .push_bind(session.id.0.to_string())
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

    loop {
      let mut tx = self.0.begin().await?;

      // Lock a bounded number of expired sessions. SKIP LOCKED allows
      // multiple cleanup workers to process different sessions concurrently.
      let expired: Vec<ExpiredAdminSessionRow> = QueryBuilder::<Postgres>::new(
        "
        SELECT id, created_at, last_used_at
         FROM admin_sessions
         WHERE revoked_at IS NULL
           AND (created_at <= ",
      )
      .push_bind(lifetime_cutoff)
      .push(" OR last_used_at <= ")
      .push_bind(idle_cutoff)
      .push(
        ")
         LIMIT ",
      )
      .push_bind(SESSION_CLEANUP_BATCH_SIZE)
      .push(" FOR UPDATE SKIP LOCKED")
      .build_query_as()
      .fetch_all(&mut *tx)
      .await?;

      if expired.is_empty() {
        tx.commit().await?;
        break;
      }

      // Calculate the actual expiration timestamp in Rust and update
      // all selected sessions with a single PostgreSQL statement.
      let mut update = QueryBuilder::<Postgres>::new(
        "
        UPDATE admin_sessions AS s
         SET revoked_at = v.revoked_at
         FROM (",
      );

      update.push_values(expired.iter(), |mut values, row| {
        let lifetime_expiry = row.created_at + policy.max_lifetime;

        let idle_expiry = row.last_used_at + policy.idle_timeout;

        let revoked_at = lifetime_expiry.min(idle_expiry);

        values.push_bind(&row.id).push_bind(revoked_at);
      });

      update.push(
        ") AS v(id, revoked_at)
         WHERE s.id = v.id
           AND s.revoked_at IS NULL",
      );

      update.build().execute(&mut *tx).await?;

      // Release row locks before processing the next batch.
      tx.commit().await?;
    }

    loop {
      let result = sqlx::query(
        "WITH expired AS (
           SELECT id FROM admin_sessions WHERE revoked_at <= $1
           ORDER BY revoked_at, id LIMIT $2 FOR UPDATE SKIP LOCKED
         )
         DELETE FROM admin_sessions AS s USING expired WHERE s.id = expired.id",
      )
      .bind(retention_cutoff)
      .bind(SESSION_CLEANUP_BATCH_SIZE)
      .execute(&self.0)
      .await?;
      if result.rows_affected() < SESSION_CLEANUP_BATCH_SIZE as u64 {
        break;
      }
    }

    Ok(())
  }

  async fn find_valid(
    &self,
    token_hash: &SecretString,
    policy: &SessionPolicy,
  ) -> DatabaseResult<Option<AdminSession>> {
    let now = Utc::now();
    let lifetime_cutoff = now - policy.max_lifetime;
    let idle_cutoff = now - policy.idle_timeout;
    let update_cutoff = now - policy.last_used_update_interval;
    let Some(mut row) = sqlx::query_as::<_, AdminSessionRow>(
      "SELECT id, username, token_hash, created_at, last_used_at
       FROM admin_sessions
       WHERE token_hash = $1 AND revoked_at IS NULL
         AND created_at > $2 AND last_used_at > $3",
    )
    .bind(token_hash.expose_secret())
    .bind(lifetime_cutoff)
    .bind(idle_cutoff)
    .fetch_optional(&self.0)
    .await?
    else {
      return Ok(None);
    };

    let id = Uuid::parse_str(&row.id).map_err(|_| DomainError::InvalidAdminSessionId)?;
    if row.last_used_at <= update_cutoff {
      // Recheck expiry and revocation under the row lock before advancing activity.
      let last_used_at = sqlx::query_scalar(
        "UPDATE admin_sessions
         SET last_used_at = GREATEST(last_used_at, $2)
         WHERE id = $1 AND revoked_at IS NULL
           AND created_at > $3 AND last_used_at > $4 AND last_used_at <= $5
         RETURNING last_used_at",
      )
      .bind(&row.id)
      .bind(now)
      .bind(lifetime_cutoff)
      .bind(idle_cutoff)
      .bind(update_cutoff)
      .fetch_optional(&self.0)
      .await?;
      let last_used_at = match last_used_at {
        Some(last_used_at) => Some(last_used_at),
        // Another request may have refreshed the session while this one waited.
        None => {
          sqlx::query_scalar(
            "SELECT last_used_at FROM admin_sessions
           WHERE id = $1 AND revoked_at IS NULL AND created_at > $2 AND last_used_at > $3",
          )
          .bind(&row.id)
          .bind(lifetime_cutoff)
          .bind(idle_cutoff)
          .fetch_optional(&self.0)
          .await?
        }
      };
      let Some(last_used_at) = last_used_at else {
        return Ok(None);
      };
      row.last_used_at = last_used_at;
    }

    Ok(Some(AdminSession {
      id: AdminId(id),
      username: row.username,
      token_hash: row.token_hash.into(),
      created_at: row.created_at,
      last_used_at: row.last_used_at,
    }))
  }

  async fn revoke(&self, session_id: Uuid) -> DatabaseResult<()> {
    let mut query = QueryBuilder::<Postgres>::new(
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
      .execute(&self.0)
      .await?;

    Ok(())
  }

  async fn revoke_by_token_hash(&self, token_hash: &SecretString) -> DatabaseResult<()> {
    sqlx::query(
      "UPDATE admin_sessions SET revoked_at = $1 WHERE token_hash = $2 AND revoked_at IS NULL",
    )
    .bind(Utc::now())
    .bind(token_hash.expose_secret())
    .execute(&self.0)
    .await?;
    Ok(())
  }
}
