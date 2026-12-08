use chrono::{DateTime, Utc};
use sqlx::types::Json;
use uuid::Uuid;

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

#[derive(Debug, sqlx::FromRow)]
pub struct ScheduleCandidateRow {
  pub id: Uuid,
  pub round_id: Uuid,
  pub content_hash: Vec<u8>,
  pub normalization_version: i32,
  pub payload: Json<SchedulePayload>,
  pub entry_count: i32,
  pub created_at: DateTime<Utc>,
}
