use thiserror::Error;

#[derive(Debug, Error)]
pub enum ChallengeError {
  #[error("The requested challenge could not be found")]
  InexistentChallenge,

  #[error("The requested challenge is expired")]
  ExpiredChallenge,

  #[error("The challenge creation time is in the future")]
  FutureCreationTime,

  #[error("A challenge with the same nonce already exists")]
  DuplicateNonce,

  #[error("The challenge store has reached its capacity")]
  CapacityReached,

  #[error("Failed to acquire a lock")]
  FailedLockAcquisition,
}

pub type ChallengeResult<T> = Result<T, ChallengeError>;
