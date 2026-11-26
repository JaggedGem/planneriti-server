use chrono::{DateTime, Utc};
use uuid::Uuid;

pub struct AdminSession {
  pub id: Uuid,
  pub username: String,
  pub token_hash: String,
  pub csrf_token: String,
  pub created_at: DateTime<Utc>,
  pub last_used_at: DateTime<Utc>,
  pub expires_at: DateTime<Utc>,
}
