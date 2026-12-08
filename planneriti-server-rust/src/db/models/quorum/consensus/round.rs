use chrono::{DateTime, Utc};

use crate::domain::{
  quorum::contributor::{ConsensusPolicy, ConsensusRoundId, NormalizationVersion, ScheduleKind},
  schedule::date_override::{Pagination, SortDirection},
};

#[derive(Debug, Clone)]
pub struct NewConsensusRound {
  pub id: ConsensusRoundId,
  pub schedule_kind: ScheduleKind,
  pub opened_at: DateTime<Utc>,
  pub policy: ConsensusPolicy,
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
