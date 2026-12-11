use std::num::TryFromIntError;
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

  #[error("The recovery date must be different from the override date")]
  SelfReferentialRecovery,

  #[error("The override mode parsed is invalid")]
  InvalidOverrideMode,

  #[error("The override source parsed is invalid")]
  InvalidOverrideSource,

  #[error("The schedule response parsed is invalid")]
  InvalidScheduleResponse,

  #[error("The etag generated is invalid")]
  InvalidEtag,

  #[error("The session id parsed is invalid")]
  InvalidAdminSessionId,

  #[error("The total rows number parsed is invalid")]
  InvalidTotalNumber,

  #[error("Failed to convert the number from a type to another")]
  InvalidNumberConversion {
    #[source]
    source: TryFromIntError,
  },

  #[error("Failed to convert the content hash to its domain representation")]
  InvalidContentHash,

  #[error("Failed to convert the request hash to its domain representation")]
  InvalidRequestHash,

  #[error("Failed to map the invalidation reason to its domain representation")]
  InvalidInvalidationReason,

  #[error("The snapshot is missing required provenance")]
  InvalidSnapshotProvenance,

  #[error("Consensus policy duration is out of range for storage in microseconds")]
  InvalidConsensusPolicyDuration,

  #[error("The closed_at and reason fields are required when the state of the round is closed")]
  RequiredClosedMetadata,

  #[error("The winning candidate id is required when the status of the round is accepted")]
  RequiredWinningCandidateId,

  #[error("The referenced consensus policy does not exist")]
  InexistentConsensusPolicy,

  #[error("This record requires an associated consensus round")]
  RequiredRoundId,

  #[error("Failed to convert the public key to its domain representation")]
  InvalidPublicKey,

  #[error("Failed to generate challenge nonce")]
  ChallengeNonceGeneration(#[source] getrandom::Error),

  #[error("The attested at timestamp is required when the attestation status is active")]
  RequiredAttestedAt,

  #[error("The suspended until timestamp is required when the contributor status is suspended")]
  RequiredSuspendedUntil,

  #[error("The invalidation reason is required when the observation is invalidated")]
  RequiredInvalidationReason,

  #[error("Contributor reputation must be between 0 and 100")]
  InvalidContributorReputation,

  #[error("Each schedule entry requires an event type")]
  RequiredScheduleEventType,

  #[error("Schedule event type must match the schedule kind")]
  ScheduleEventTypeMismatch,
}

pub type DomainResult<T> = Result<T, DomainError>;

#[cfg(test)]
mod tests {
  use pretty_assertions::assert_eq;

  use super::DomainError;

  #[test]
  fn messages_are_stable_and_safe_to_log() {
    for (error, expected) in [
      (
        DomainError::InvalidPeriodNumber,
        "The period number should be positive",
      ),
      (
        DomainError::DuplicatePeriodNumber,
        "The schedule contains duplicate period numbers",
      ),
      (
        DomainError::InvalidStartEndTime,
        "The end time should be after the start time",
      ),
      (DomainError::InvalidTimeFormat, "The time parsed is invalid"),
      (
        DomainError::InvalidOverrideMode,
        "The override mode parsed is invalid",
      ),
      (
        DomainError::InvalidOverrideSource,
        "The override source parsed is invalid",
      ),
      (
        DomainError::InvalidScheduleResponse,
        "The schedule response parsed is invalid",
      ),
      (DomainError::InvalidEtag, "The etag generated is invalid"),
    ] {
      assert_eq!(error.to_string(), expected);
    }
  }
}
