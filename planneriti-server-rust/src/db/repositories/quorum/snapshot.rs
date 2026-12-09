use sqlx::query_as;

use crate::{
  common::PaginatedResult,
  db::{
    Database, DatabaseResult,
    models::quorum::snapshot::{NewScheduleSnapshot, ScheduleSnapshotRow, SnapshotListQuery},
  },
  domain::quorum::contributor::{
    NormalizationVersion, ScheduleContentHash, ScheduleKind, ScheduleSnapshot, ScheduleSnapshotId,
  },
};

/// Stores immutable schedule snapshots.
pub trait ScheduleSnapshotRepository: Send + Sync {
  fn create(
    &self,
    snapshot: NewScheduleSnapshot,
  ) -> impl Future<Output = DatabaseResult<ScheduleSnapshot>> + Send;

  fn find_by_id(
    &self,
    id: ScheduleSnapshotId,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleSnapshot>>> + Send;

  /// Returns the most recently created snapshot matching the kind, version, and hash.
  fn find_by_hash(
    &self,
    kind: ScheduleKind,
    normalization_version: NormalizationVersion,
    content_hash: &ScheduleContentHash,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleSnapshot>>> + Send;

  /// Returns the most recently created snapshot for the schedule kind.
  fn find_latest(
    &self,
    kind: ScheduleKind,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleSnapshot>>> + Send;

  fn list(
    &self,
    query: SnapshotListQuery,
  ) -> impl Future<Output = DatabaseResult<PaginatedResult<ScheduleSnapshot>>> + Send;
}

impl ScheduleSnapshotRepository for Database {
  async fn find_by_id(&self, id: ScheduleSnapshotId) -> DatabaseResult<Option<ScheduleSnapshot>> {
    let row = query_as::<_, ScheduleSnapshotRow>(
      r#"
      SELECT id, schedule_kind, round_id, candidate_id, content_hash, 
        normalization_version, payload, source, created_at, verified_by
      FROM schedule_snapshots
      WHERE id = $1
      "#,
    )
    .bind(id.0)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn find_by_hash(
    &self,
    kind: ScheduleKind,
    normalization_version: NormalizationVersion,
    content_hash: &ScheduleContentHash,
  ) -> DatabaseResult<Option<ScheduleSnapshot>> {
    let row = query_as::<_, ScheduleSnapshotRow>(
      r#"
      SELECT id, schedule_kind, round_id, candidate_id, content_hash, 
        normalization_version, payload, source, created_at, verified_by
      FROM schedule_snapshots
      WHERE schedule_kind = $1
        AND normalization_version = $2
        AND content_hash = $3
      "#,
    )
    .bind(kind)
    .bind(i32::from(normalization_version.0))
    .bind(content_hash.0)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }
}
