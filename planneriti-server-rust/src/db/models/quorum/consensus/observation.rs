use chrono::{DateTime, Utc};

use crate::domain::{
  quorum::contributor::{
    CandidateId, ConsensusRoundId, ContributorId, ObservationId, ObservationRequestHash,
    ObservationRequestId, VotingPowerSnapshot,
  },
  schedule::date_override::{Pagination, SortDirection},
};

#[derive(Debug, Clone)]
pub struct NewScheduleObservation {
  pub id: ObservationId,
  pub round_id: ConsensusRoundId,
  pub candidate_id: CandidateId,
  pub contributor_id: ContributorId,
  pub request_id: ObservationRequestId,
  pub request_hash: ObservationRequestHash,
  pub voting_power: VotingPowerSnapshot,
  pub observed_at: DateTime<Utc>,
  pub submitted_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CandidateVoteSummary {
  pub candidate_id: CandidateId,
  pub contributor_count: u64,
  pub established_count: u64,
  pub total_weight: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ObservationListQuery {
  pub filters: ObservationFilters,
  pub pagination: Pagination,
  pub sorting: ObservationSorting,
}

#[derive(Debug, Clone, Default)]
pub struct ObservationFilters {
  pub round_id: Option<ConsensusRoundId>,
  pub candidate_id: Option<CandidateId>,
  pub contributor_id: Option<ContributorId>,
  pub is_invalidated: Option<bool>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ObservationSorting {
  pub field: ObservationSortField,
  pub direction: SortDirection,
}

#[derive(Debug, Clone, Copy, Default)]
pub enum ObservationSortField {
  #[default]
  SubmittedAt,
  ObservedAt,
}
