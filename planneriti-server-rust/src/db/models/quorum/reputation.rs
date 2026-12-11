use chrono::{DateTime, Utc};
use uuid::Uuid;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, sqlx::Type)]
#[sqlx(type_name = "reputation_event_kind", rename_all = "snake_case")]
pub enum ReputationEventKindRow {
  ConsensusAgreement,
  ConsensusDisagreement,
  MaliciousSubmission,
  AdministrativeAdjustment,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ReputationEventRow {
  pub id: Uuid,
  pub contributor_id: Uuid,
  pub round_id: Option<Uuid>,
  pub kind: ReputationEventKindRow,
  pub previous_reputation: i16,
  pub delta: i16,
  pub new_reputation: i16,
  pub reason: Option<String>,
  pub created_at: DateTime<Utc>,
  pub created_by: Option<Uuid>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ReputationEventListRow {
  #[sqlx(flatten)]
  pub event: ReputationEventRow,
  pub total: i64,
}
