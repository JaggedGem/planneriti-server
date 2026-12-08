use crate::{
  db::{DatabaseResult, models::quorum::consensus::candidate::NewScheduleCandidate},
  domain::quorum::contributor::{
    CandidateId, ConsensusRoundId, ScheduleCandidate, ScheduleContentHash,
  },
};

pub trait ScheduleCandidateRepository: Send + Sync {
  /// Returns the existing or newly created candidate for this round and content hash.
  /// Concurrent submissions of identical content resolve to the same candidate.
  fn find_or_create_candidate(
    &self,
    candidate: NewScheduleCandidate,
  ) -> impl Future<Output = DatabaseResult<ScheduleCandidate>> + Send;

  fn find_candidate(
    &self,
    id: CandidateId,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleCandidate>>> + Send;

  fn find_candidate_by_hash(
    &self,
    round_id: ConsensusRoundId,
    content_hash: &ScheduleContentHash,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleCandidate>>> + Send;

  fn list_candidates(
    &self,
    round_id: ConsensusRoundId,
  ) -> impl Future<Output = DatabaseResult<Vec<ScheduleCandidate>>> + Send;
}
