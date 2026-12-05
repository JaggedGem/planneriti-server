use axum::http::request::Parts;
pub use axum_governor::extractor::PeerIp;
use axum_governor::{ExtractionError, KeyExtractor, KeyOutcome};
use uuid::Uuid;

use crate::{
  domain::admin::session::AdminSession, http::middleware::rate_limit::error::RateLimitError,
};

#[derive(Debug, Clone, Copy)]
pub struct AdminSessionRateLimitKeyExtractor;

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub struct AdminSessionRateLimitKey(pub Uuid);

impl KeyExtractor for AdminSessionRateLimitKeyExtractor {
  type Key = AdminSessionRateLimitKey;

  fn extract(&self, parts: &Parts) -> Result<KeyOutcome<Self::Key>, ExtractionError> {
    let session = parts
      .extensions
      .get::<AdminSession>()
      .ok_or_else(|| ExtractionError::Other(Box::new(RateLimitError::MissingAdminSession)))?;

    Ok(KeyOutcome::new(AdminSessionRateLimitKey(session.id)))
  }
}

#[cfg(test)]
mod tests {
  use axum::http::Request;
  use chrono::Utc;

  use super::*;

  #[test]
  fn key_requires_a_session_extension_and_uses_its_id() {
    let (mut parts, ()) = Request::new(()).into_parts();
    let extractor = AdminSessionRateLimitKeyExtractor;

    assert!(matches!(
      extractor.extract(&parts),
      Err(ExtractionError::Other(error))
        if matches!(error.downcast_ref::<RateLimitError>(), Some(RateLimitError::MissingAdminSession))
    ));

    let id = Uuid::new_v4();
    let now = Utc::now();
    parts.extensions.insert(AdminSession {
      id,
      username: "admin".into(),
      token_hash: "test-token-hash".into(),
      created_at: now,
      last_used_at: now,
    });
    assert_eq!(
      extractor.extract(&parts).unwrap().key,
      AdminSessionRateLimitKey(id)
    );
  }
}
