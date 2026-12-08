use crate::{
  common::PaginatedResult,
  db::{
    DatabaseResult,
    models::quorum::snapshot::{NewScheduleSnapshot, SnapshotListQuery},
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
