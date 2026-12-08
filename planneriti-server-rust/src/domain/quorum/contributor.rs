use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use tokio::time::Instant;
use uuid::Uuid;

use crate::domain::admin::session::AdminId;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContributorPublicKey([u8; 32]);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ContributorId(pub Uuid);

pub enum ContributorStatus {
  Active,
  Suspended {
    until: DateTime<Utc>,
    reason: Option<String>,
  },
  Blocked {
    reason: Option<String>,
  },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ContributorReputation(u16);

pub enum AttestationStatus {
  Verified,
  Unverified,
}

pub struct Contributor {
  pub id: ContributorId,
  pub public_key: ContributorPublicKey,
  pub status: ContributorStatus,
  pub reputation: ContributorReputation,
  pub attestation_status: AttestationStatus,
  pub attested_at: Option<DateTime<Utc>>,
  pub created_at: DateTime<Utc>,
  pub last_seen_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChallengeNonce([u8; 32]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChallengePurpose {
  Registration,
  AttestationRenewal { contributor_id: ContributorId },
}

pub struct ContributorChallenge {
  pub nonce: ChallengeNonce,
  pub purpose: ChallengePurpose,
  pub created_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CandidateId(pub Uuid);

pub enum ConsensusResolution {
  Accepted { winning_candidate_id: CandidateId },
  NoQuorum,
  Rejected,
  Cancelled,
}

pub enum ConsensusRoundStatus {
  Open,
  Closed {
    closed_at: DateTime<Utc>,
    resolution: ConsensusResolution,
  },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ConsensusRoundId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScheduleKind {
  Exam,
  Thesis,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsensusPolicy {
  pub min_duration: Duration,
  pub max_duration: Duration,

  pub min_contributors: u32,
  pub min_winning_votes: u32,
  pub min_agreement_bps: u16,
}

pub struct ConsensusRound {
  pub id: ConsensusRoundId,
  pub schedule_kind: ScheduleKind,
  pub opened_at: DateTime<Utc>,
  pub policy: ConsensusPolicy,
  pub status: ConsensusRoundStatus,
  pub normalization_version: NormalizationVersion,
}

impl ConsensusRound {
  pub fn min_close_at(&self) -> DateTime<Utc> {
    self.opened_at + self.policy.min_duration
  }

  pub fn expires_at(&self) -> DateTime<Utc> {
    self.opened_at + self.policy.max_duration
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScheduleContentHash(pub [u8; 32]);

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SchedulePayload {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NormalizationVersion(pub u16);

pub struct ScheduleCandidate {
  pub id: CandidateId,
  pub round_id: ConsensusRoundId,
  pub content_hash: ScheduleContentHash,
  pub payload: SchedulePayload,
  pub normalization_version: NormalizationVersion,
  pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ObservationId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidationReason {
  ContributorRevoked,
  MaliciousSubmission,
  ValidationFailure,
  AdministrativeAction,
}

#[derive(Debug, Clone)]
pub struct ObservationInvalidation {
  pub invalidated_at: DateTime<Utc>,
  pub reason: InvalidationReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ObservationRequestHash(pub [u8; 32]);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ObservationRequestId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VotingWeight(pub u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VotingPowerSnapshot {
  pub weight: VotingWeight,
  pub is_established: bool,
}

#[derive(Debug, Clone)]
pub struct ScheduleObservation {
  pub id: ObservationId,
  pub round_id: ConsensusRoundId,
  pub candidate_id: CandidateId,
  pub contributor_id: ContributorId,

  // Idempotency
  pub request_id: ObservationRequestId,
  pub request_hash: ObservationRequestHash,

  // Voting power snapshot
  pub voting_power: VotingPowerSnapshot,

  // Lifecycle
  pub observed_at: DateTime<Utc>,
  pub submitted_at: DateTime<Utc>,
  pub invalidation: Option<ObservationInvalidation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScheduleSnapshotId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleSnapshotSource {
  Consensus {
    round_id: ConsensusRoundId,
    candidate_id: CandidateId,
  },
  AdminVerified {
    verified_by: AdminId,
  },
}

#[derive(Debug, Clone)]
pub struct ScheduleSnapshot {
  pub id: ScheduleSnapshotId,
  pub schedule_kind: ScheduleKind,
  pub content_hash: ScheduleContentHash,
  pub normalization_version: NormalizationVersion,
  pub payload: SchedulePayload,
  pub source: ScheduleSnapshotSource,
  pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SchedulePublicationId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulePublicationReason {
  InitialPublication,
  ConsensusAccepted { round_id: ConsensusRoundId },
  AdminOverride,
  AdminCorrection,
  Rollback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulePublicationActor {
  System,
  Admin(AdminId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchedulePublicationStatus {
  Active,
  Superseded { superseded_at: DateTime<Utc> },
}

#[derive(Debug, Clone)]
pub struct SchedulePublication {
  pub id: SchedulePublicationId,
  pub schedule_kind: ScheduleKind,
  pub snapshot_id: ScheduleSnapshotId,
  pub reason: SchedulePublicationReason,
  pub published_at: DateTime<Utc>,
  pub verified_at: DateTime<Utc>,
  pub published_by: SchedulePublicationActor,
  pub status: SchedulePublicationStatus,
}

impl SchedulePublication {
  pub fn is_active(&self) -> bool {
    matches!(self.status, SchedulePublicationStatus::Active)
  }

  pub fn is_stale(&self, now: DateTime<Utc>, ttl: Duration) -> bool {
    now >= self.verified_at + ttl
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReputationEventId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReputationDelta(pub i32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReputationEventKind {
  ConsensusAgreement { round_id: ConsensusRoundId },
  ConsensusDisagreement { round_id: ConsensusRoundId },
  MaliciousSubmission { round_id: ConsensusRoundId },
  AdministrativeAdjustment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReputationEventActor {
  System,
  Admin(AdminId),
}

#[derive(Debug, Clone)]
pub struct ReputationEvent {
  pub id: ReputationEventId,
  pub contributor_id: ContributorId,
  pub kind: ReputationEventKind,
  pub previous_reputation: ContributorReputation,
  pub new_reputation: ContributorReputation,
  pub reason: Option<String>,
  pub created_at: DateTime<Utc>,
  pub created_by: ReputationEventActor,
}

impl ReputationEvent {
  pub fn delta(&self) -> ReputationDelta {
    ReputationDelta(i32::from(self.new_reputation.0) - i32::from(self.previous_reputation.0))
  }
}
