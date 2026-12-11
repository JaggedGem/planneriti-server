use tokio::time::Instant;

use crate::domain::{
  error::{DomainError, DomainResult},
  quorum::contributor::ContributorId,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChallengeNonce([u8; 32]);

impl ChallengeNonce {
  pub fn generate() -> DomainResult<Self> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(DomainError::ChallengeNonceGeneration)?;
    Ok(Self(bytes))
  }

  pub const fn as_bytes(&self) -> &[u8; 32] {
    &self.0
  }

  pub const fn from_bytes(bytes: [u8; 32]) -> Self {
    Self(bytes)
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChallengePurpose {
  Registration,
  AttestationRenewal { contributor_id: ContributorId },
}

#[derive(Debug, Clone)]
pub struct ContributorChallenge {
  pub nonce: ChallengeNonce,
  pub purpose: ChallengePurpose,
  pub created_at: Instant,
}
