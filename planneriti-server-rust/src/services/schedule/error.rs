use thiserror::Error;

use crate::{
  db::DatabaseError, domain::error::DomainError, integrations::ceiti::error::CeitiError,
};

#[derive(Debug, Error)]
pub enum ScheduleServiceError {
  #[error("Database operation failed")]
  Database(#[from] DatabaseError),

  #[error("CEITI API request failed")]
  Ceiti(#[from] CeitiError),

  #[error("Response to domain conversion failed")]
  Domain(#[from] DomainError),
}

pub type ScheduleServiceResult<T> = Result<T, ScheduleServiceError>;
