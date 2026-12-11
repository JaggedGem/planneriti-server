use sqlx::{query_as, query_scalar};

use crate::{
  db::{Database, DatabaseResult, models::quorum::consensus::policy::ConsensusPolicyRow},
  domain::{
    error::DomainError,
    quorum::contributor::{ConsensusPolicy, ConsensusPolicyId},
  },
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

impl ConsensusPolicyRepository for Database {
  async fn find_or_create_policy(
    &self,
    policy: &ConsensusPolicy,
  ) -> DatabaseResult<ConsensusPolicyId> {
    let min_duration_micros = policy
      .min_duration
      .num_microseconds()
      .ok_or(DomainError::InvalidConsensusPolicyDuration)?;
    let max_duration_micros = policy
      .max_duration
      .num_microseconds()
      .ok_or(DomainError::InvalidConsensusPolicyDuration)?;
    let min_contributors = i64::from(policy.min_contributors);
    let min_winning_votes = i64::from(policy.min_winning_votes);
    let min_established_supporters = i64::from(policy.min_established_supporters);
    let min_agreement_bps = i16::try_from(policy.min_agreement_bps)
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;

    let inserted = query_scalar(
      r#"
      INSERT INTO consensus_policies (
        min_duration_micros, max_duration_micros, min_contributors,
        min_winning_votes, min_agreement_bps, min_established_supporters
      ) VALUES ($1, $2, $3, $4, $5, $6)
      ON CONFLICT ON CONSTRAINT consensus_policies_settings_key DO NOTHING
      RETURNING id
      "#,
    )
    .bind(min_duration_micros)
    .bind(max_duration_micros)
    .bind(min_contributors)
    .bind(min_winning_votes)
    .bind(min_agreement_bps)
    .bind(min_established_supporters)
    .fetch_optional(&self.0)
    .await?;

    if let Some(id) = inserted {
      return Ok(ConsensusPolicyId(id));
    }

    // A new statement can see the policy inserted by a concurrent request.
    let id = query_scalar(
      r#"
      SELECT id FROM consensus_policies
      WHERE min_duration_micros = $1 AND max_duration_micros = $2
        AND min_contributors = $3 AND min_winning_votes = $4 AND min_agreement_bps = $5
        AND min_established_supporters = $6
      "#,
    )
    .bind(min_duration_micros)
    .bind(max_duration_micros)
    .bind(min_contributors)
    .bind(min_winning_votes)
    .bind(min_agreement_bps)
    .bind(min_established_supporters)
    .fetch_one(&self.0)
    .await?;

    Ok(ConsensusPolicyId(id))
  }

  async fn find_policy(&self, id: ConsensusPolicyId) -> DatabaseResult<Option<ConsensusPolicy>> {
    let row = query_as::<_, ConsensusPolicyRow>(
      r#"
      SELECT id, min_duration_micros, max_duration_micros, min_contributors,
        min_winning_votes, min_agreement_bps, min_established_supporters
      FROM consensus_policies
      WHERE id = $1
      "#,
    )
    .bind(id.0)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }
}
