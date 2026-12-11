use anyhow::{Result, ensure};
use chrono::Duration;
use serde::Deserialize;

use super::{common::deserialize_duration, file::FileConfig};

use crate::domain::quorum::contributor::ContributorReputation;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuorumConfig {
  pub enabled: bool,
  pub automatic_publication: bool,
  #[serde(deserialize_with = "deserialize_duration")]
  pub evaluation_interval: Duration,
  pub consensus: ConsensusConfig,
  pub publication: PublicationConfig,
  pub contributors: ContributorsConfig,
  pub reputation: ReputationConfig,
  pub challenges: ChallengesConfig,
  pub security: QuorumSecurityConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsensusConfig {
  #[serde(deserialize_with = "deserialize_duration")]
  pub min_duration: Duration,
  #[serde(deserialize_with = "deserialize_duration")]
  pub max_duration: Duration,
  pub min_contributors: u32,
  pub min_winning_votes: u32,
  pub min_established_supporters: u32,
  pub min_agreement_bps: u16,
  #[serde(deserialize_with = "deserialize_duration")]
  pub retry_delay: Duration,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationConfig {
  #[serde(deserialize_with = "deserialize_duration")]
  pub revalidation_interval: Duration,
  #[serde(deserialize_with = "deserialize_duration")]
  pub stale_after: Duration,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContributorsConfig {
  pub initial_reputation: u16,
  pub max_reputation: u16,
  pub established_min_reputation: u16,
  #[serde(deserialize_with = "deserialize_duration")]
  pub established_min_age: Duration,
  pub established_min_accepted_rounds: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReputationConfig {
  pub agreement_reward: u16,
  pub disagreement_penalty: u16,
  pub malicious_submission_penalty: u16,
  #[serde(deserialize_with = "deserialize_duration")]
  pub reward_cooldown: Duration,
  pub voting_weights: VotingWeights,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VotingWeights {
  pub restricted: u16,
  pub new: u16,
  pub established: u16,
  pub trusted: u16,
  pub highly_trusted: u16,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengesConfig {
  #[serde(deserialize_with = "deserialize_duration")]
  pub ttl: Duration,
  pub capacity: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuorumSecurityConfig {
  #[serde(deserialize_with = "deserialize_duration")]
  pub request_clock_tolerance: Duration,
  pub max_observation_bytes: usize,
  pub attestation_required_for_established: bool,
}

impl Default for QuorumConfig {
  fn default() -> Self {
    FileConfig::defaults().quorum
  }
}

impl QuorumConfig {
  pub(super) fn validate(&self) -> Result<()> {
    for (name, duration) in [
      ("evaluation_interval", self.evaluation_interval),
      ("consensus.min_duration", self.consensus.min_duration),
      ("consensus.max_duration", self.consensus.max_duration),
      ("consensus.retry_delay", self.consensus.retry_delay),
      (
        "publication.revalidation_interval",
        self.publication.revalidation_interval,
      ),
      ("publication.stale_after", self.publication.stale_after),
      ("challenges.ttl", self.challenges.ttl),
    ] {
      ensure!(
        duration > Duration::zero(),
        "quorum.{name} must be positive"
      );
    }
    ensure!(
      self.consensus.min_duration <= self.consensus.max_duration,
      "quorum.consensus.min_duration cannot exceed quorum.consensus.max_duration"
    );
    ensure!(
      self.consensus.min_contributors > 0,
      "quorum.consensus.min_contributors must be positive"
    );
    ensure!(
      self.consensus.min_winning_votes > 0,
      "quorum.consensus.min_winning_votes must be positive"
    );
    ensure!(
      (1..=10_000).contains(&self.consensus.min_agreement_bps),
      "quorum.consensus.min_agreement_bps must be between 1 and 10000"
    );
    ensure!(
      self.publication.revalidation_interval <= self.publication.stale_after,
      "quorum.publication.revalidation_interval cannot exceed quorum.publication.stale_after"
    );
    ensure!(
      self.contributors.initial_reputation <= self.contributors.max_reputation,
      "quorum.contributors.initial_reputation cannot exceed quorum.contributors.max_reputation"
    );
    ensure!(
      self.contributors.established_min_reputation <= self.contributors.max_reputation,
      "quorum.contributors.established_min_reputation cannot exceed quorum.contributors.max_reputation"
    );
    ensure!(
      self.challenges.capacity > 0,
      "quorum.challenges.capacity must be positive"
    );
    ensure!(
      self.security.max_observation_bytes > 0,
      "quorum.security.max_observation_bytes must be positive"
    );
    ensure!(
      self.contributors.max_reputation <= ContributorReputation::MAX,
      format!(
        "quorum.contributors.max_reputation must not exceed {}",
        ContributorReputation::MAX
      )
    );
    Ok(())
  }
}
