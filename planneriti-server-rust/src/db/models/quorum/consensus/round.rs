use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::{
  quorum::contributor::{ConsensusPolicyId, ConsensusRoundId, NormalizationVersion, ScheduleKind},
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "consensus_round_status", rename_all = "snake_case")]
pub enum ConsensusRoundStatusRow {
  #[sqlx(rename = "collecting")]
  Open,
  Accepted,
  #[sqlx(rename = "expired")]
  NoQuorum,
  Rejected,
  Cancelled,
}

pub use ConsensusRoundStatusRow as ConsensusRoundStatusFilter;

impl ConsensusRoundStatusRow {
  pub(crate) fn resolution(self) -> Option<ConsensusResolutionRow> {
    match self {
      Self::Open => None,
      Self::Accepted => Some(ConsensusResolutionRow::Accepted),
      Self::NoQuorum => Some(ConsensusResolutionRow::NoQuorum),
      Self::Rejected => Some(ConsensusResolutionRow::Rejected),
      Self::Cancelled => Some(ConsensusResolutionRow::Cancelled),
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "round_resolution", rename_all = "snake_case")]
pub enum ConsensusResolutionRow {
  Accepted,
  NoQuorum,
  Rejected,
  Cancelled,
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
  pub schedule_kind: ScheduleKind,
  pub opened_at: DateTime<Utc>,

  #[sqlx(flatten)]
  pub policy: ConsensusPolicyRow,
  pub status: ConsensusRoundStatusRow,
  pub normalization_version: i32,
  pub min_close_at: DateTime<Utc>,
  pub expires_at: DateTime<Utc>,
  pub closed_at: Option<DateTime<Utc>>,
  pub winning_candidate_id: Option<Uuid>,
  pub resolution: Option<ConsensusResolutionRow>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ConsensusRoundListRow {
  #[sqlx(flatten)]
  pub round: ConsensusRoundRow,
  pub total: i64,
}
