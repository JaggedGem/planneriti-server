use chrono::{DateTime, Utc};

use crate::domain::{
  quorum::contributor::{
    ScheduleKind, SchedulePublication, SchedulePublicationActor, SchedulePublicationId,
    SchedulePublicationReason, ScheduleSnapshot, ScheduleSnapshotId,
  },
  schedule::date_override::{Pagination, SortDirection},
};

#[derive(Debug, Clone)]
pub struct NewSchedulePublication {
  pub id: SchedulePublicationId,
  pub schedule_kind: ScheduleKind,
  pub snapshot_id: ScheduleSnapshotId,
  pub reason: SchedulePublicationReason,
  pub published_at: DateTime<Utc>,
  pub verified_at: DateTime<Utc>,
  pub published_by: SchedulePublicationActor,
}

#[derive(Debug, Clone)]
pub struct PublishedSchedule {
  pub publication: SchedulePublication,
  pub snapshot: ScheduleSnapshot,
}

#[derive(Debug, Clone, Default)]
pub struct PublicationListQuery {
  pub filters: PublicationFilters,
  pub pagination: Pagination,
  pub sorting: PublicationSorting,
}

#[derive(Debug, Clone, Default)]
pub struct PublicationFilters {
  pub schedule_kind: Option<ScheduleKind>,
  pub snapshot_id: Option<ScheduleSnapshotId>,
  pub is_active: Option<bool>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PublicationSorting {
  pub field: PublicationSortField,
  pub direction: SortDirection,
}

#[derive(Debug, Clone, Copy, Default)]
pub enum PublicationSortField {
  #[default]
  PublishedAt,
  VerifiedAt,
}
