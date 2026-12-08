use chrono::{DateTime, Utc};

use crate::domain::quorum::contributor::{
  CandidateId, ConsensusRoundId, NormalizationVersion, ScheduleContentHash, SchedulePayload,
};

#[derive(Debug, Clone)]
pub struct NewScheduleCandidate {
  pub id: CandidateId,
  pub round_id: ConsensusRoundId,
  pub content_hash: ScheduleContentHash,
  pub normalization_version: NormalizationVersion,
  pub payload: SchedulePayload,
  pub entry_count: u32,
  pub created_at: DateTime<Utc>,
}
