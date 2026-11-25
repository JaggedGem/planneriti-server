use thiserror::Error;

#[derive(Debug, Error)]
pub enum DomainError {
  #[error("The period number should be positive")]
  InvalidPeriodNumber,

  #[error("The schedule contains duplicate period numbers")]
  DuplicatePeriodNumber,

  #[error("The end time should be after the start time")]
  InvalidStartEndTime,

  #[error("The time parsed is invalid")]
  InvalidTimeFormat,

  #[error("The override mode parsed is invalid")]
  InvalidOverrideMode,

  #[error("The override source parsed is invalid")]
  InvalidOverrideSource,

  #[error("The schedule response parsed is invalid")]
  InvalidScheduleResponse,

  #[error("The etag generated is invalid")]
  InvalidEtag,
}

pub type DomainResult<T> = Result<T, DomainError>;
