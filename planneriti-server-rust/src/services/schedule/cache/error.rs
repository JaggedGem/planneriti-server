use thiserror::Error;

use crate::domain::error::DomainError;

#[derive(Debug, Error)]
pub enum ScheduleCacheError {
  #[error("ETag generation failed")]
  Etag {
    #[source]
    source: DomainError,
  },

  #[error("An internal domain error occurred")]
  Internal {
    #[source]
    source: DomainError,
  },
}

pub type ScheduleCacheResult<T> = Result<T, ScheduleCacheError>;

impl From<DomainError> for ScheduleCacheError {
  fn from(value: DomainError) -> Self {
    match value {
      DomainError::InvalidScheduleResponse => Self::Etag { source: value },
      _ => Self::Internal { source: value },
    }
  }
}

#[cfg(test)]
mod tests {
  use std::error::Error as _;

  use pretty_assertions::assert_eq;

  use super::*;

  #[test]
  fn maps_domain_errors_to_cache_errors() {
    let error = ScheduleCacheError::from(DomainError::InvalidScheduleResponse);
    assert!(matches!(
      error,
      ScheduleCacheError::Etag {
        source: DomainError::InvalidScheduleResponse
      }
    ));
    assert_eq!(error.to_string(), "ETag generation failed");
    assert!(error.source().is_some());

    let error = ScheduleCacheError::from(DomainError::InvalidEtag);
    assert!(matches!(
      error,
      ScheduleCacheError::Internal {
        source: DomainError::InvalidEtag
      }
    ));
    assert_eq!(error.to_string(), "An internal domain error occurred");
    assert!(error.source().is_some());
  }
}
