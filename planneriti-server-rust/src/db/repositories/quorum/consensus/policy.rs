use crate::{
  db::DatabaseResult,
  domain::quorum::contributor::{ConsensusPolicy, ConsensusPolicyId},
};

pub trait ConsensusPolicyRepository: Send + Sync {
  /// Returns the ID of the immutable policy with these settings.
  /// Concurrent requests with identical settings resolve to the same ID.
  fn find_or_create_policy(
    &self,
    policy: &ConsensusPolicy,
  ) -> impl Future<Output = DatabaseResult<ConsensusPolicyId>> + Send;

  fn find_policy(
    &self,
    id: ConsensusPolicyId,
  ) -> impl Future<Output = DatabaseResult<Option<ConsensusPolicy>>> + Send;
}
