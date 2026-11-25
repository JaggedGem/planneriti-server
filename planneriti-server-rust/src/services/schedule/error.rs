use thiserror::Error;

use crate::{
  db::DatabaseError, domain::error::DomainError, integrations::ceiti::error::CeitiError,
};

#[derive(Debug, Error)]
pub enum ScheduleServiceError {
  #[error("Database operation failed")]
  Database(DatabaseError),

  #[error("CEITI API request failed")]
  Ceiti(#[from] CeitiError),

  #[error("Response to domain conversion failed")]
  Domain(#[from] DomainError),
}

impl From<DatabaseError> for ScheduleServiceError {
  fn from(error: DatabaseError) -> Self {
    match error {
      DatabaseError::Domain(error) => Self::Domain(error),
      error => Self::Database(error),
    }
  }
}

pub type ScheduleServiceResult<T> = Result<T, ScheduleServiceError>;
