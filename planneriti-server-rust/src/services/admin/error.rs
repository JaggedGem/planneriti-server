use thiserror::Error;

use crate::{db::DatabaseError, domain::error::DomainError};

#[derive(Debug, Error)]
pub enum AdminAuthServiceError {
  #[error("Database operation failed")]
  Database(#[source] DatabaseError),

  #[error("The stored admin session data is invalid")]
  Domain(#[from] DomainError),

  #[error("Invalid credentials")]
  InvalidCredentials,

  #[error("Invalid token")]
  InvalidToken,

  #[error("Password verification is busy")]
  PasswordChecksBusy,

  #[error("Password verification task failed")]
  PasswordCheckFailed(#[source] tokio::task::JoinError),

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

pub type AdminAuthServiceResult<T> = Result<T, AdminAuthServiceError>;

#[cfg(test)]
mod tests {
  use super::*;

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
}
