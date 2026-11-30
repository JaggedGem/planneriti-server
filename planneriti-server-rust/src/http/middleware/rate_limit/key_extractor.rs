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
