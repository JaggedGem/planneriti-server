use chrono::{DateTime, Utc};

#[derive(Debug, sqlx::FromRow)]
pub struct AdminSessionRow {
  pub id: String,
  pub username: String,
  pub token_hash: String,
  pub created_at: DateTime<Utc>,
  pub last_used_at: DateTime<Utc>,
  pub revoked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct AdminSessionTruncatedRow {
  pub id: String,
  pub token_hash: String,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ExpiredAdminSessionRow {
  pub id: String,
  pub created_at: DateTime<Utc>,
  pub last_used_at: DateTime<Utc>,
}
