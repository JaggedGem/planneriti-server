use axum_extra::headers::ETag;

use crate::domain::error::DomainError;
use crate::http::dto::schedule::ScheduleResponse;
use crate::services::schedule::cache::error::ScheduleCacheResult;

pub fn generate_etag(response: &ScheduleResponse) -> ScheduleCacheResult<ETag> {
  let bytes = serde_json::to_vec(response).map_err(|_| DomainError::InvalidScheduleResponse)?;

  let hash = blake3::hash(&bytes);

  Ok(
    format!("\"{}\"", hash.to_hex())
      .parse()
      .map_err(|_| DomainError::InvalidEtag)?,
  )
}
