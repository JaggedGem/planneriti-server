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
