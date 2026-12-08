use crate::domain::{
  quorum::contributor::{
    ConsensusRoundId, ContributorId, ReputationDelta, ReputationEventActor, ReputationEventKind,
  },
  schedule::date_override::{Pagination, SortDirection},
};

#[derive(Debug, Clone)]
pub struct ReputationChange {
  pub contributor_id: ContributorId,
  pub kind: ReputationEventKind,
  pub delta: ReputationDelta,
  pub reason: Option<String>,
  pub created_by: ReputationEventActor,
}

#[derive(Debug, Clone, Default)]
pub struct ReputationEventListQuery {
  pub filters: ReputationEventFilters,
  pub pagination: Pagination,
  /// Direction for ordering by creation time.
  pub sort_direction: SortDirection,
}

#[derive(Debug, Clone, Default)]
pub struct ReputationEventFilters {
  pub contributor_id: Option<ContributorId>,
  pub round_id: Option<ConsensusRoundId>,
  pub kind: Option<ReputationEventKindFilter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReputationEventKindFilter {
  ConsensusAgreement,
  ConsensusDisagreement,
  MaliciousSubmission,
  AdministrativeAdjustment,
}
