use chrono::NaiveDateTime;

#[derive(Debug, sqlx::FromRow)]
pub struct UserRow {
  pub id: i64,
  pub email: String,
  pub password_hash: String,
  pub encryption_salt: String,
  pub encryption_nonce: String,
  pub is_active: Option<bool>,
  pub is_verified: Option<bool>,
  pub verification_token: Option<String>,
  pub reset_token: Option<String>,
  pub reset_token_expires: Option<NaiveDateTime>,
  pub created_at: NaiveDateTime,
  pub last_login: Option<NaiveDateTime>,
}
