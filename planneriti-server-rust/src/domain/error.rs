use thiserror::Error;

#[derive(Debug, Error)]
pub enum DomainError {
  #[error("The end time should be after the start time")]
  InvalidStartEndTime,
}

pub type DomainResult<T> = Result<T, DomainError>;
