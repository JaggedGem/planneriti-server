use chrono::{DateTime, Utc};
use sqlx::types::Json;
use uuid::Uuid;

use crate::domain::{
  quorum::contributor::{
    ConsensusPolicyId, ConsensusRoundId, NormalizationVersion, ScheduleKind, SchedulePayload,
  },
  schedule::date_override::{Pagination, SortDirection},
};

use super::policy::ConsensusPolicyRow;

#[derive(Debug, Clone)]
pub struct NewConsensusRound {
  pub id: ConsensusRoundId,
  pub schedule_kind: ScheduleKind,
  pub opened_at: DateTime<Utc>,
  pub policy_id: ConsensusPolicyId,
  pub normalization_version: NormalizationVersion,
}

#[derive(Debug, Clone, Default)]
pub struct ConsensusRoundListQuery {
  pub filters: ConsensusRoundFilters,
  pub pagination: Pagination,
  pub sorting: ConsensusRoundSorting,
}

#[derive(Debug, Clone, Default)]
pub struct ConsensusRoundFilters {
  pub schedule_kind: Option<ScheduleKind>,
  pub status: Option<ConsensusRoundStatusFilter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsensusRoundStatusFilter {
  Open,
  Accepted,
  NoQuorum,
  Rejected,
  Cancelled,
}

impl std::fmt::Display for ConsensusRoundStatusFilter {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(match self {
      Self::Open => "open",
      Self::Accepted => "accepted",
      Self::NoQuorum => "no_quorum",
      Self::Cancelled => "cancelled",
      Self::Rejected => "rejected",
    })
  }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ConsensusRoundSorting {
  pub field: ConsensusRoundSortField,
  pub direction: SortDirection,
}

#[derive(Debug, Clone, Copy, Default)]
pub enum ConsensusRoundSortField {
  #[default]
  OpenedAt,
  ExpiresAt,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ConsensusRoundRow {
  #[sqlx(rename = "round_id")]
  pub id: Uuid,
  pub schedule_kind: String,
  pub opened_at: DateTime<Utc>,

  #[sqlx(flatten)]
  pub policy: ConsensusPolicyRow,
  pub status: String,
  pub normalization_version: i32,
  pub min_close_at: DateTime<Utc>,
  pub expires_at: DateTime<Utc>,
  pub closed_at: Option<DateTime<Utc>>,
  pub winning_candidate_id: Option<Uuid>,
  pub resolution: Option<String>,
  pub result: Option<Json<SchedulePayload>>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ConsensusRoundListRow {
  #[sqlx(flatten)]
  pub round: ConsensusRoundRow,
  pub total: i64,
}
