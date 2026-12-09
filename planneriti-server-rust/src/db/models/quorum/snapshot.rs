use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::{
  quorum::contributor::{
    NormalizationVersion, ScheduleContentHash, ScheduleKind, SchedulePayload, ScheduleSnapshotId,
    ScheduleSnapshotSource,
  },
  schedule::date_override::{Pagination, SortDirection},
};

#[derive(Debug, Clone)]
pub struct NewScheduleSnapshot {
  pub id: ScheduleSnapshotId,
  pub schedule_kind: ScheduleKind,
  pub content_hash: ScheduleContentHash,
  pub normalization_version: NormalizationVersion,
  pub payload: SchedulePayload,
  pub source: ScheduleSnapshotSource,
  pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct SnapshotListQuery {
  pub filters: SnapshotFilters,
  pub pagination: Pagination,
  /// Direction for ordering by creation time.
  pub sort_direction: SortDirection,
}

#[derive(Debug, Clone, Default)]
pub struct SnapshotFilters {
  pub schedule_kind: Option<ScheduleKind>,
  pub normalization_version: Option<NormalizationVersion>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ScheduleSnapshotRow {
  pub id: Uuid,
  pub schedule_kind: ScheduleKind,
  pub round_id: Option<Uuid>,
  pub candidate_id: Option<Uuid>,
  pub content_hash: Vec<u8>,
  pub normalization_version: i32,

  #[sqlx(json)]
  pub payload: SchedulePayload,

  pub source: ScheduleSnapshotSourceRow,
  pub created_at: DateTime<Utc>,
  pub verified_by: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, sqlx::Type)]
#[sqlx(type_name = "snapshot_source", rename_all = "snake_case")]
pub enum ScheduleSnapshotSourceRow {
  Consensus,
  AdminVerified,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ScheduleSnapshotListRow {
  #[sqlx(flatten)]
  pub snapshot: ScheduleSnapshotRow,
  pub total: i64,
}
