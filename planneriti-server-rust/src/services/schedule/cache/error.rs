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
