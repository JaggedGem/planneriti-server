use crate::{
  common::PaginatedResult,
  db::{
    DatabaseResult,
    models::quorum::consensus::observation::{
      CandidateVoteSummary, NewScheduleObservation, ObservationListQuery,
    },
  },
  domain::quorum::contributor::{
    CandidateId, ConsensusRoundId, ContributorId, ObservationId, ObservationInvalidation,
    ObservationRequestId, ScheduleObservation,
  },
};

pub trait ScheduleObservationRepository: Send + Sync {
  fn create_observation(
    &self,
    observation: NewScheduleObservation,
  ) -> impl Future<Output = DatabaseResult<ScheduleObservation>> + Send;

  fn find_observation(
    &self,
    id: ObservationId,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleObservation>>> + Send;

  fn find_contributor_observation(
    &self,
    round_id: ConsensusRoundId,
    contributor_id: ContributorId,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleObservation>>> + Send;

  fn find_observation_by_request(
    &self,
    contributor_id: ContributorId,
    request_id: ObservationRequestId,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleObservation>>> + Send;

  fn list_observations(
    &self,
    query: ObservationListQuery,
  ) -> impl Future<Output = DatabaseResult<PaginatedResult<ScheduleObservation>>> + Send;

  fn list_candidate_observations(
    &self,
    candidate_id: CandidateId,
  ) -> impl Future<Output = DatabaseResult<Vec<ScheduleObservation>>> + Send;

  fn invalidate_observation(
    &self,
    id: ObservationId,
    invalidation: ObservationInvalidation,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleObservation>>> + Send;

  /// Aggregates valid observations with positive voting weight by candidate.
  fn aggregate_votes(
    &self,
    round_id: ConsensusRoundId,
  ) -> impl Future<Output = DatabaseResult<Vec<CandidateVoteSummary>>> + Send;

  /// Counts accepted rounds where the contributor has a valid observation for the winner.
  fn count_successful_rounds(
    &self,
    contributor_id: ContributorId,
  ) -> impl Future<Output = DatabaseResult<u64>> + Send;
}
