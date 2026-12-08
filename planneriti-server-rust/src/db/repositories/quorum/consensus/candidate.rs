use sqlx::{Postgres, query, query_as, types::Json};

use crate::{
  db::{
    Database, DatabaseError, DatabaseResult,
    models::quorum::consensus::candidate::{NewScheduleCandidate, ScheduleCandidateRow},
  },
  domain::{
    error::{DomainError, DomainResult},
    quorum::contributor::{CandidateId, ConsensusRoundId, ScheduleCandidate, ScheduleContentHash},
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

impl ScheduleCandidateRepository for Database {
  async fn find_candidate(&self, id: CandidateId) -> DatabaseResult<Option<ScheduleCandidate>> {
    let row = query_as::<Postgres, ScheduleCandidateRow>(
      r#"
      SELECT id, round_id, content_hash, normalization_version, payload, entry_count, created_at
      FROM schedule_candidates
      WHERE id = $1
      "#,
    )
    .bind(id.0)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn find_candidate_by_hash(
    &self,
    round_id: ConsensusRoundId,
    content_hash: &ScheduleContentHash,
  ) -> DatabaseResult<Option<ScheduleCandidate>> {
    let row = query_as::<Postgres, ScheduleCandidateRow>(
      r#"
      SELECT id, round_id, content_hash, normalization_version, payload, entry_count, created_at
      FROM schedule_candidates
      WHERE round_id = $1 AND content_hash = $2
      "#,
    )
    .bind(round_id.0)
    .bind(content_hash.0)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn list_candidates(
    &self,
    round_id: ConsensusRoundId,
  ) -> DatabaseResult<Vec<ScheduleCandidate>> {
    let rows = query_as::<Postgres, ScheduleCandidateRow>(
      r#"
      SELECT id, round_id, content_hash, normalization_version, payload, entry_count, created_at
      FROM schedule_candidates
      WHERE round_id = $1
      "#,
    )
    .bind(round_id.0)
    .fetch_all(&self.0)
    .await?;

    Ok(
      rows
        .into_iter()
        .map(TryInto::try_into)
        .collect::<DomainResult<Vec<ScheduleCandidate>>>()?,
    )
  }

  async fn find_or_create_candidate(
    &self,
    candidate: NewScheduleCandidate,
  ) -> DatabaseResult<ScheduleCandidate> {
    if let Some(existing) = self
      .find_candidate_by_hash(candidate.round_id, &candidate.content_hash)
      .await?
    {
      return Ok(existing);
    }

    let result = query(
      r#"
    INSERT INTO schedule_candidates (
      id, round_id, content_hash, normalization_version, 
      payload, entry_count, created_at
    ) VALUES (
      $1, $2, $3, $4, $5, $6, $7
    ) ON CONFLICT (round_id, content_hash) DO NOTHING
    "#,
    )
    .bind(candidate.id.0)
    .bind(candidate.round_id.0)
    .bind(candidate.content_hash.0)
    .bind(i32::from(candidate.normalization_version.0))
    .bind(Json(candidate.payload.clone()))
    .bind(
      i32::try_from(candidate.entry_count)
        .map_err(|source| DomainError::InvalidNumberConversion { source })?,
    )
    .bind(candidate.created_at)
    .execute(&self.0)
    .await?;

    if result.rows_affected() == 0 {
      return self
        .find_candidate_by_hash(candidate.round_id, &candidate.content_hash)
        .await?
        .ok_or(DatabaseError::ScheduleCandidateNotFound);
    }

    Ok(ScheduleCandidate {
      id: candidate.id,
      round_id: candidate.round_id,
      content_hash: candidate.content_hash,
      payload: candidate.payload,
      normalization_version: candidate.normalization_version,
      created_at: candidate.created_at,
    })
  }
}
