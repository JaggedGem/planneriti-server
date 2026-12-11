use chrono::{DateTime, Duration, Utc};
use tokio::time::Instant;
use uuid::Uuid;

pub use super::schedule::{ScheduleKind, SchedulePayload};

use crate::{
  db::models::quorum::{
    consensus::{
      candidate::ScheduleCandidateRow,
      observation::ScheduleObservationRow,
      policy::ConsensusPolicyRow,
      round::{ConsensusResolutionRow, ConsensusRoundRow},
    },
    contributor::{AttestationStatusRow, ContributorRow, ContributorStatusRow},
    publication::{SchedulePublicationReasonRow, SchedulePublicationRow},
    reputation::{ReputationEventKindRow, ReputationEventRow},
    snapshot::{ScheduleSnapshotRow, ScheduleSnapshotSourceRow},
  },
  domain::{
    admin::session::AdminId,
    error::{DomainError, DomainResult},
  },
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContributorPublicKey(pub [u8; 32]);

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

impl ContributorReputation {
  pub const MAX: u16 = 100;

  pub fn new(value: u16) -> DomainResult<Self> {
    if value > Self::MAX {
      return Err(DomainError::InvalidContributorReputation);
    }
    Ok(Self(value))
  }

  pub const fn get(self) -> u16 {
    self.0
  }
}

pub enum AttestationStatus {
  Verified { attested_at: DateTime<Utc> },
  Unverified,
}

pub struct Contributor {
  pub id: ContributorId,
  pub public_key: ContributorPublicKey,
  pub status: ContributorStatus,
  pub reputation: ContributorReputation,
  pub attestation_status: AttestationStatus,
  pub created_at: DateTime<Utc>,
  pub last_seen_at: DateTime<Utc>,
}

impl TryFrom<ContributorRow> for Contributor {
  type Error = DomainError;

  fn try_from(row: ContributorRow) -> DomainResult<Self> {
    let public_key: [u8; 32] = row
      .public_key
      .try_into()
      .map_err(|_| DomainError::InvalidPublicKey)?;

    let attestation_status: AttestationStatus = match row.attestation_status {
      AttestationStatusRow::Verified => {
        let attested_at = row.attested_at.ok_or(DomainError::RequiredAttestedAt)?;
        AttestationStatus::Verified { attested_at }
      }
      AttestationStatusRow::Unverified => AttestationStatus::Unverified,
    };

    let contributor_status: ContributorStatus = match row.status {
      ContributorStatusRow::Active => ContributorStatus::Active,
      ContributorStatusRow::Blocked => ContributorStatus::Blocked {
        reason: row.status_reason,
      },
      ContributorStatusRow::Suspended => {
        let suspended_until = row
          .suspended_until
          .ok_or(DomainError::RequiredSuspendedUntil)?;

        ContributorStatus::Suspended {
          until: suspended_until,
          reason: row.status_reason,
        }
      }
    };

    let reputation: u16 = row
      .reputation
      .try_into()
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;

    Ok(Self {
      id: ContributorId(row.id),
      public_key: ContributorPublicKey(public_key),
      attestation_status,
      status: contributor_status,
      created_at: row.created_at,
      reputation: ContributorReputation::new(reputation)?,
      last_seen_at: row.last_seen_at,
    })
  }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
pub struct ConsensusPolicyId(pub i64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsensusPolicy {
  pub min_duration: Duration,
  pub max_duration: Duration,

  pub min_contributors: u32,
  pub min_winning_votes: u32,
  pub min_established_supporters: u32,
  pub min_agreement_bps: u16,
}

impl TryFrom<ConsensusPolicyRow> for ConsensusPolicy {
  type Error = DomainError;

  fn try_from(row: ConsensusPolicyRow) -> DomainResult<Self> {
    Ok(Self {
      min_duration: Duration::microseconds(row.min_duration_micros),
      max_duration: Duration::microseconds(row.max_duration_micros),
      min_contributors: u32::try_from(row.min_contributors)
        .map_err(|source| DomainError::InvalidNumberConversion { source })?,
      min_winning_votes: u32::try_from(row.min_winning_votes)
        .map_err(|source| DomainError::InvalidNumberConversion { source })?,
      min_established_supporters: u32::try_from(row.min_established_supporters)
        .map_err(|source| DomainError::InvalidNumberConversion { source })?,
      min_agreement_bps: u16::try_from(row.min_agreement_bps)
        .map_err(|source| DomainError::InvalidNumberConversion { source })?,
    })
  }
}

pub struct ConsensusRound {
  pub id: ConsensusRoundId,
  pub schedule_kind: ScheduleKind,
  pub opened_at: DateTime<Utc>,
  pub policy: ConsensusPolicy,
  pub status: ConsensusRoundStatus,
  pub normalization_version: NormalizationVersion,
  pub min_close_at: DateTime<Utc>,
  pub expires_at: DateTime<Utc>,
}

impl ConsensusRound {
  pub fn min_close_at(&self) -> DateTime<Utc> {
    self.opened_at + self.policy.min_duration
  }

  pub fn expires_at(&self) -> DateTime<Utc> {
    self.opened_at + self.policy.max_duration
  }
}

impl TryFrom<ConsensusRoundRow> for ConsensusRound {
  type Error = DomainError;

  fn try_from(row: ConsensusRoundRow) -> DomainResult<Self> {
    let normalization_version: u16 = row
      .normalization_version
      .try_into()
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;
    let policy: ConsensusPolicy = row.policy.try_into()?;
    let status = match row.status.resolution() {
      None => ConsensusRoundStatus::Open,
      Some(default_resolution) => {
        // Older closed rounds can lack an explicit resolution.
        let resolution = match row.resolution.unwrap_or(default_resolution) {
          ConsensusResolutionRow::NoQuorum => ConsensusResolution::NoQuorum,
          ConsensusResolutionRow::Rejected => ConsensusResolution::Rejected,
          ConsensusResolutionRow::Cancelled => ConsensusResolution::Cancelled,
          ConsensusResolutionRow::Accepted => ConsensusResolution::Accepted {
            winning_candidate_id: CandidateId(
              row
                .winning_candidate_id
                .ok_or(DomainError::RequiredWinningCandidateId)?,
            ),
          },
        };

        ConsensusRoundStatus::Closed {
          closed_at: row.closed_at.ok_or(DomainError::RequiredClosedMetadata)?,
          resolution,
        }
      }
    };

    Ok(Self {
      id: ConsensusRoundId(row.id),
      schedule_kind: row.schedule_kind,
      normalization_version: NormalizationVersion(normalization_version),
      opened_at: row.opened_at,
      policy,
      status,
      min_close_at: row.min_close_at,
      expires_at: row.expires_at,
    })
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScheduleContentHash(pub [u8; 32]);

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

impl TryFrom<ScheduleCandidateRow> for ScheduleCandidate {
  type Error = DomainError;

  fn try_from(row: ScheduleCandidateRow) -> DomainResult<Self> {
    let hash: [u8; 32] = row
      .content_hash
      .try_into()
      .map_err(|_| DomainError::InvalidContentHash)?;

    let normalization_version: u16 = row
      .normalization_version
      .try_into()
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;

    Ok(ScheduleCandidate {
      id: CandidateId(row.id),
      round_id: ConsensusRoundId(row.round_id),
      content_hash: ScheduleContentHash(hash),
      created_at: row.created_at,
      normalization_version: NormalizationVersion(normalization_version),
      payload: row.payload.0,
    })
  }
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

impl TryFrom<&str> for InvalidationReason {
  type Error = DomainError;

  fn try_from(value: &str) -> DomainResult<Self> {
    match value {
      "contributor_revoked" => Ok(Self::ContributorRevoked),
      "malicious_submission" => Ok(Self::MaliciousSubmission),
      "validation_failure" => Ok(Self::ValidationFailure),
      "administrative_action" => Ok(Self::AdministrativeAction),
      _ => Err(DomainError::InvalidInvalidationReason),
    }
  }
}

impl InvalidationReason {
  pub const fn as_str(&self) -> &'static str {
    match self {
      Self::ContributorRevoked => "contributor_revoked",
      Self::MaliciousSubmission => "malicious_submission",
      Self::ValidationFailure => "validation_failure",
      Self::AdministrativeAction => "administrative_action",
    }
  }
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

impl TryFrom<ScheduleObservationRow> for ScheduleObservation {
  type Error = DomainError;

  fn try_from(row: ScheduleObservationRow) -> DomainResult<Self> {
    let hash: [u8; 32] = row
      .request_hash
      .try_into()
      .map_err(|_| DomainError::InvalidRequestHash)?;

    let invalidation = match row.invalidated_at {
      Some(val) => Some(ObservationInvalidation {
        invalidated_at: val,
        reason: row
          .invalidation_reason
          .ok_or(DomainError::RequiredInvalidationReason)?
          .as_str()
          .try_into()?,
      }),
      None => None,
    };

    let voting_weight: u16 = row
      .voting_weight
      .try_into()
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;

    let voting_power = VotingPowerSnapshot {
      weight: VotingWeight(voting_weight),
      is_established: row.is_established,
    };

    Ok(ScheduleObservation {
      id: ObservationId(row.id),
      round_id: ConsensusRoundId(row.round_id),
      candidate_id: CandidateId(row.candidate_id),
      contributor_id: ContributorId(row.contributor_id),
      request_id: ObservationRequestId(row.request_id),
      request_hash: ObservationRequestHash(hash),
      invalidation,
      voting_power,
      observed_at: row.observed_at,
      submitted_at: row.submitted_at,
    })
  }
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

impl TryFrom<ScheduleSnapshotRow> for ScheduleSnapshot {
  type Error = DomainError;

  fn try_from(row: ScheduleSnapshotRow) -> DomainResult<Self> {
    let content_hash = row
      .content_hash
      .try_into()
      .map_err(|_| DomainError::InvalidContentHash)?;
    let normalization_version = u16::try_from(row.normalization_version)
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;
    let source = match row.source {
      ScheduleSnapshotSourceRow::Consensus => ScheduleSnapshotSource::Consensus {
        round_id: ConsensusRoundId(row.round_id.ok_or(DomainError::InvalidSnapshotProvenance)?),
        candidate_id: CandidateId(
          row
            .candidate_id
            .ok_or(DomainError::InvalidSnapshotProvenance)?,
        ),
      },
      ScheduleSnapshotSourceRow::AdminVerified => ScheduleSnapshotSource::AdminVerified {
        verified_by: AdminId(
          row
            .verified_by
            .ok_or(DomainError::InvalidSnapshotProvenance)?,
        ),
      },
    };

    Ok(Self {
      id: ScheduleSnapshotId(row.id),
      schedule_kind: row.schedule_kind,
      content_hash: ScheduleContentHash(content_hash),
      normalization_version: NormalizationVersion(normalization_version),
      payload: row.payload,
      source,
      created_at: row.created_at,
    })
  }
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

impl TryFrom<SchedulePublicationRow> for SchedulePublication {
  type Error = DomainError;

  fn try_from(row: SchedulePublicationRow) -> DomainResult<Self> {
    let reason = match row.reason {
      SchedulePublicationReasonRow::AdminCorrection => SchedulePublicationReason::AdminCorrection,
      SchedulePublicationReasonRow::AdminOverride => SchedulePublicationReason::AdminOverride,
      SchedulePublicationReasonRow::ConsensusAccepted => {
        let round_id = row.round_id.ok_or(DomainError::RequiredRoundId)?;

        SchedulePublicationReason::ConsensusAccepted {
          round_id: ConsensusRoundId(round_id),
        }
      }
      SchedulePublicationReasonRow::InitialPublication => {
        SchedulePublicationReason::InitialPublication
      }
      SchedulePublicationReasonRow::Rollback => SchedulePublicationReason::Rollback,
    };

    let published_by = match row.published_by {
      Some(val) => SchedulePublicationActor::Admin(AdminId(val)),
      None => SchedulePublicationActor::System,
    };

    let status = match row.superseded_at {
      Some(val) => SchedulePublicationStatus::Superseded { superseded_at: val },
      None => SchedulePublicationStatus::Active,
    };

    Ok(Self {
      id: SchedulePublicationId(row.id),
      schedule_kind: row.schedule_kind,
      snapshot_id: ScheduleSnapshotId(row.snapshot_id),
      reason,
      published_at: row.published_at,
      verified_at: row.verified_at,
      published_by,
      status,
    })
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

impl TryFrom<ReputationEventRow> for ReputationEvent {
  type Error = DomainError;

  fn try_from(row: ReputationEventRow) -> DomainResult<Self> {
    let kind: ReputationEventKind = match row.kind {
      ReputationEventKindRow::AdministrativeAdjustment => {
        ReputationEventKind::AdministrativeAdjustment
      }
      ReputationEventKindRow::ConsensusAgreement => {
        let round_id = row.round_id.ok_or(DomainError::RequiredRoundId)?;

        ReputationEventKind::ConsensusAgreement {
          round_id: ConsensusRoundId(round_id),
        }
      }
      ReputationEventKindRow::ConsensusDisagreement => {
        let round_id = row.round_id.ok_or(DomainError::RequiredRoundId)?;

        ReputationEventKind::ConsensusDisagreement {
          round_id: ConsensusRoundId(round_id),
        }
      }

      ReputationEventKindRow::MaliciousSubmission => {
        let round_id = row.round_id.ok_or(DomainError::RequiredRoundId)?;

        ReputationEventKind::MaliciousSubmission {
          round_id: ConsensusRoundId(round_id),
        }
      }
    };

    let previous_reputation: u16 = row
      .previous_reputation
      .try_into()
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;

    let new_reputation: u16 = row
      .new_reputation
      .try_into()
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;

    let created_by: ReputationEventActor = match row.created_by {
      Some(val) => ReputationEventActor::Admin(AdminId(val)),
      None => ReputationEventActor::System,
    };

    Ok(Self {
      id: ReputationEventId(row.id),
      contributor_id: ContributorId(row.contributor_id),
      kind,
      created_at: row.created_at,
      previous_reputation: ContributorReputation::new(previous_reputation)?,
      new_reputation: ContributorReputation::new(new_reputation)?,
      reason: row.reason,
      created_by,
    })
  }
}
