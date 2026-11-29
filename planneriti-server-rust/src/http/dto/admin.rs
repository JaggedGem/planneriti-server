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
