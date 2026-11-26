use chrono::{DateTime, Utc};
use uuid::Uuid;

pub struct AdminSession {
  pub id: Uuid,
  pub username: String,
  pub token_hash: String,
  pub created_at: DateTime<Utc>,
  pub last_used_at: DateTime<Utc>,
}

pub struct NewAdminSession {
  pub username: String,
  pub token_hash: String,
  pub created_at: DateTime<Utc>,
  pub last_used_at: DateTime<Utc>,
}
