use chrono::{DateTime, Utc};

use crate::{
  common::PaginatedResult,
  db::{
    DatabaseResult,
    models::quorum::consensus::round::{ConsensusRoundListQuery, NewConsensusRound},
  },
  domain::quorum::contributor::{
    ConsensusResolution, ConsensusRound, ConsensusRoundId, ScheduleKind,
  },
};

pub trait ConsensusRoundRepository: Send + Sync {
  /// Creates an open round with the supplied policy and normalization version.
  fn create_round(
    &self,
    round: NewConsensusRound,
  ) -> impl Future<Output = DatabaseResult<ConsensusRound>> + Send;

  fn find_round(
    &self,
    id: ConsensusRoundId,
  ) -> impl Future<Output = DatabaseResult<Option<ConsensusRound>>> + Send;

  fn find_active_round(
    &self,
    kind: ScheduleKind,
  ) -> impl Future<Output = DatabaseResult<Option<ConsensusRound>>> + Send;

  fn find_latest_round(
    &self,
    kind: ScheduleKind,
  ) -> impl Future<Output = DatabaseResult<Option<ConsensusRound>>> + Send;

  fn list_rounds(
    &self,
    query: ConsensusRoundListQuery,
  ) -> impl Future<Output = DatabaseResult<PaginatedResult<ConsensusRound>>> + Send;

  fn list_evaluable_rounds(
    &self,
    now: DateTime<Utc>,
  ) -> impl Future<Output = DatabaseResult<Vec<ConsensusRound>>> + Send;

  fn find_round_for_update(
    &self,
    id: ConsensusRoundId,
  ) -> impl Future<Output = DatabaseResult<Option<ConsensusRound>>> + Send;

  fn finalize_round(
    &self,
    id: ConsensusRoundId,
    finalization: ConsensusResolution,
  ) -> impl Future<Output = DatabaseResult<Option<ConsensusRound>>> + Send;
}
