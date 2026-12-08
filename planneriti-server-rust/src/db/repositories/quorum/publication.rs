use chrono::{DateTime, Utc};

use crate::{
  common::PaginatedResult,
  db::{
    DatabaseResult,
    models::quorum::publication::{
      NewSchedulePublication, PublicationListQuery, PublishedSchedule,
    },
  },
  domain::quorum::contributor::{ScheduleKind, SchedulePublication, SchedulePublicationId},
};

pub trait SchedulePublicationRepository: Send + Sync {
  /// Creates an active publication. A replacement shares a transaction with
  /// [`supersede_current`](Self::supersede_current).
  fn create(
    &self,
    publication: NewSchedulePublication,
  ) -> impl Future<Output = DatabaseResult<SchedulePublication>> + Send;

  fn find_by_id(
    &self,
    id: SchedulePublicationId,
  ) -> impl Future<Output = DatabaseResult<Option<SchedulePublication>>> + Send;

  fn find_current(
    &self,
    kind: ScheduleKind,
  ) -> impl Future<Output = DatabaseResult<Option<SchedulePublication>>> + Send;

  fn find_current_with_snapshot(
    &self,
    kind: ScheduleKind,
  ) -> impl Future<Output = DatabaseResult<Option<PublishedSchedule>>> + Send;

  fn supersede_current(
    &self,
    kind: ScheduleKind,
    superseded_at: DateTime<Utc>,
  ) -> impl Future<Output = DatabaseResult<Option<SchedulePublication>>> + Send;

  fn list_history(
    &self,
    query: PublicationListQuery,
  ) -> impl Future<Output = DatabaseResult<PaginatedResult<SchedulePublication>>> + Send;
}
