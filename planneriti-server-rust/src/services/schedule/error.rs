use thiserror::Error;

use crate::{
  db::DatabaseError,
  domain::{error::DomainError, schedule::OverrideId},
  integrations::ceiti::error::CeitiError,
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

pub type DateOverrideServiceResult<T> = Result<T, DateOverrideServiceError>;

#[derive(Debug, Error)]
pub enum DateOverrideServiceError {
  #[error("Database operation failed")]
  Database(DatabaseError),

  #[error("Response to domain conversion failed")]
  Domain(#[from] DomainError),

  #[error("The requested override id was not found")]
  NotFound(OverrideId),

  #[error("At least one field must be provided for updating.")]
  EmptyUpdate,
}

impl From<DatabaseError> for DateOverrideServiceError {
  fn from(error: DatabaseError) -> Self {
    match error {
      DatabaseError::Domain(error) => Self::Domain(error),
      error => Self::Database(error),
    }
  }
}

pub type ScheduleServiceResult<T> = Result<T, ScheduleServiceError>;

#[cfg(test)]
mod tests {
  use pretty_assertions::assert_eq;

  use super::*;
  use crate::db::DatabaseError;

  #[test]
  fn database_domain_errors_are_promoted_to_domain_variants() {
    assert!(matches!(
      ScheduleServiceError::from(DatabaseError::Domain(DomainError::InvalidPeriodNumber)),
      ScheduleServiceError::Domain(DomainError::InvalidPeriodNumber)
    ));
    assert!(matches!(
      ScheduleServiceError::from(DatabaseError::NoPeriods),
      ScheduleServiceError::Database(DatabaseError::NoPeriods)
    ));
  }

  #[test]
  fn messages_are_stable_and_do_not_leak_sources() {
    for (error, expected) in [
      (
        ScheduleServiceError::Database(DatabaseError::NoPeriods),
        "Database operation failed",
      ),
      (
        ScheduleServiceError::Domain(DomainError::InvalidEtag),
        "Response to domain conversion failed",
      ),
      (
        ScheduleServiceError::Ceiti(CeitiError::RequestFailed { error: None }),
        "CEITI API request failed",
      ),
    ] {
      assert_eq!(error.to_string(), expected);
    }
  }
}
