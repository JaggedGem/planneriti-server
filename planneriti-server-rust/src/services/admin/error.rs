use std::error::Error as StdError;

use thiserror::Error;

use crate::{db::DatabaseError, domain::error::DomainError};

#[derive(Debug, Error)]
pub enum AdminAuthServiceError {
  #[error("Database operation failed")]
  Database(DatabaseError),

  #[error("The stored admin session data is invalid")]
  Domain(#[from] DomainError),

  #[error("Invalid credentials")]
  InvalidCredentials,

  #[error("Invalid token")]
  InvalidToken,

  #[error("Failed to access the session cache")]
  Cache(#[source] Box<dyn StdError + Send + Sync + 'static>),

  #[error("Failed to generate session token")]
  TokenGeneration(#[source] getrandom::Error),
}

impl From<DatabaseError> for AdminAuthServiceError {
  fn from(error: DatabaseError) -> Self {
    match error {
      DatabaseError::Domain(error) => Self::Domain(error),
      error => Self::Database(error),
    }
  }
}

impl From<crate::common::CacheError> for AdminAuthServiceError {
  fn from(error: crate::common::CacheError) -> Self {
    Self::Cache(Box::new(error))
  }
}

pub type AdminAuthServiceResult<T> = Result<T, AdminAuthServiceError>;

#[cfg(test)]
mod tests {
  use super::*;
  use crate::common::CacheError;

  #[test]
  fn database_errors_keep_domain_and_infrastructure_failures_distinct() {
    assert!(matches!(
      AdminAuthServiceError::from(DatabaseError::Domain(DomainError::InvalidEtag)),
      AdminAuthServiceError::Domain(DomainError::InvalidEtag)
    ));
    assert!(matches!(
      AdminAuthServiceError::from(DatabaseError::Unavailable {
        source: sqlx::Error::PoolClosed
      }),
      AdminAuthServiceError::Database(DatabaseError::Unavailable {
        source: sqlx::Error::PoolClosed
      })
    ));
  }

  #[test]
  fn cache_error_conversion_preserves_its_source() {
    let error = AdminAuthServiceError::from(CacheError::InvalidEtag);
    assert!(matches!(
      error
        .source()
        .and_then(|source| source.downcast_ref::<CacheError>()),
      Some(CacheError::InvalidEtag)
    ));
  }
}
