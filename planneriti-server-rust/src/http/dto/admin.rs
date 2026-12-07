use chrono::{DateTime, Utc};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
pub struct LoginPayload {
  pub username: String,
  pub password: SecretString,
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
  pub username: String,
  pub authenticated: bool,
}

#[derive(Debug, Serialize)]
pub struct GetSessionResponse {
  pub authenticated: bool,
  pub expires_at: DateTime<Utc>,
  pub username: String,
}
