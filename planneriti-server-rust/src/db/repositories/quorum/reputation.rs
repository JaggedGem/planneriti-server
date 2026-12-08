use crate::{
  common::PaginatedResult,
  db::{
    DatabaseResult,
    models::quorum::reputation::{ReputationChange, ReputationEventListQuery},
  },
  domain::quorum::contributor::{
    ConsensusRoundId, ContributorId, ReputationEvent, ReputationEventId, ScheduleKind,
  },
};

pub trait ReputationRepository: Send + Sync {
  /// Applies a change under a contributor row lock and records the resulting event
  /// in the same transaction.
  fn apply_change(
    &self,
    change: ReputationChange,
  ) -> impl Future<Output = DatabaseResult<ReputationEvent>> + Send;

  /// Applies the batch in one transaction and acquires contributor locks in a
  /// consistent order.
  fn apply_changes(
    &self,
    changes: Vec<ReputationChange>,
  ) -> impl Future<Output = DatabaseResult<Vec<ReputationEvent>>> + Send;

  fn find_event(
    &self,
    id: ReputationEventId,
  ) -> impl Future<Output = DatabaseResult<Option<ReputationEvent>>> + Send;

  fn list_events(
    &self,
    query: ReputationEventListQuery,
  ) -> impl Future<Output = DatabaseResult<PaginatedResult<ReputationEvent>>> + Send;

  fn find_round_reward(
    &self,
    contributor_id: ContributorId,
    round_id: ConsensusRoundId,
  ) -> impl Future<Output = DatabaseResult<Option<ReputationEvent>>> + Send;

  fn find_last_reward(
    &self,
    contributor_id: ContributorId,
    kind: ScheduleKind,
  ) -> impl Future<Output = DatabaseResult<Option<ReputationEvent>>> + Send;
}
