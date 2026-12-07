use chrono::{DateTime, Utc};
use secrecy::SecretString;
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct AdminId(pub Uuid);

#[derive(Serialize, Clone, Debug)]
pub struct AdminSession {
  pub id: AdminId,
  pub username: String,

  #[serde(skip_serializing)]
  pub token_hash: SecretString,
  pub created_at: DateTime<Utc>,
  pub last_used_at: DateTime<Utc>,
}

pub struct NewAdminSession {
  pub id: AdminId,
  pub username: String,
  pub token_hash: SecretString,
  pub created_at: DateTime<Utc>,
  pub last_used_at: DateTime<Utc>,
}

pub struct AdminLoginResult {
  pub session: AdminSession,
  pub token: SecretString,
}

#[cfg(test)]
mod tests {
  use chrono::{TimeZone, Utc};

  use super::*;

  fn session() -> AdminSession {
    AdminSession {
      id: AdminId(Uuid::nil()),
      username: "admin".into(),
      token_hash: "super-secret-token-hash".into(),
      created_at: Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
      last_used_at: Utc.with_ymd_and_hms(2026, 1, 1, 0, 5, 0).unwrap(),
    }
  }

  #[test]
  fn token_hash_is_never_serialized() {
    let json = serde_json::to_string(&session()).unwrap();

    assert!(!json.contains("super-secret-token-hash"));
    assert!(json.contains("admin"));
  }

  #[test]
  fn token_hash_is_redacted_in_debug_output() {
    let debug = format!("{:?}", session());

    assert!(!debug.contains("super-secret-token-hash"));
    assert!(debug.contains("[REDACTED]"));
  }
}
