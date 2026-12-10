use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::{
  db::models::quorum::snapshot::{ScheduleSnapshotRow, ScheduleSnapshotSourceRow},
  domain::{
    error::{DomainError, DomainResult},
    quorum::contributor::{
      ScheduleKind, SchedulePayload, SchedulePublication, SchedulePublicationActor,
      SchedulePublicationId, SchedulePublicationReason, ScheduleSnapshot, ScheduleSnapshotId,
    },
    schedule::date_override::{Pagination, SortDirection},
  },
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "publication_reason", rename_all = "snake_case")]
pub enum SchedulePublicationReasonRow {
  InitialPublication,
  ConsensusAccepted,
  AdminOverride,
  AdminCorrection,
  Rollback,
}

#[derive(Debug, sqlx::FromRow)]
pub struct SchedulePublicationRow {
  pub id: Uuid,
  pub schedule_kind: ScheduleKind,
  pub snapshot_id: Uuid,
  pub round_id: Option<Uuid>,
  pub reason: SchedulePublicationReasonRow,
  pub published_at: DateTime<Utc>,
  pub verified_at: DateTime<Utc>,
  pub superseded_at: Option<DateTime<Utc>>,
  pub published_by: Option<Uuid>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct PublishedScheduleRow {
  #[sqlx(flatten)]
  pub publication: SchedulePublicationRow,
  pub snapshot_round_id: Option<Uuid>,
  pub candidate_id: Option<Uuid>,
  pub content_hash: Vec<u8>,
  pub normalization_version: i32,
  #[sqlx(json)]
  pub payload: SchedulePayload,
  pub source: ScheduleSnapshotSourceRow,
  pub created_at: DateTime<Utc>,
  pub verified_by: Option<Uuid>,
}

impl TryFrom<PublishedScheduleRow> for PublishedSchedule {
  type Error = DomainError;

  fn try_from(row: PublishedScheduleRow) -> DomainResult<Self> {
    let snapshot = ScheduleSnapshotRow {
      id: row.publication.snapshot_id,
      schedule_kind: row.publication.schedule_kind,
      round_id: row.snapshot_round_id,
      candidate_id: row.candidate_id,
      content_hash: row.content_hash,
      normalization_version: row.normalization_version,
      payload: row.payload,
      source: row.source,
      created_at: row.created_at,
      verified_by: row.verified_by,
    };

    Ok(Self {
      publication: row.publication.try_into()?,
      snapshot: snapshot.try_into()?,
    })
  }
}

#[derive(Debug, sqlx::FromRow)]
pub struct SchedulePublicationListRow {
  #[sqlx(flatten)]
  pub publication: SchedulePublicationRow,
  pub total: i64,
}
