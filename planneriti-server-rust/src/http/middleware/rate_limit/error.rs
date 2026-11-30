use thiserror::Error;

#[derive(Debug, Error)]
pub enum RateLimitError {
  #[error("admin session extension is missing from request")]
  MissingAdminSession,
}

#[cfg(test)]
mod tests {
  use pretty_assertions::assert_eq;

  use super::*;

  #[test]
  fn messages_are_stable_and_safe_to_log() {
    assert_eq!(
      RateLimitError::MissingAdminSession.to_string(),
      "admin session extension is missing from request"
    );
  }
}
