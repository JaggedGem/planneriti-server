use sqlx::{
  PgConnection, PgExecutor, Postgres, Transaction, query, query_as, query_scalar, types::Json,
};

use crate::{
  db::{
    Database, DatabaseError, DatabaseResult,
    models::quorum::consensus::candidate::{NewScheduleCandidate, ScheduleCandidateRow},
  },
  domain::{
    error::{DomainError, DomainResult},
    quorum::contributor::{CandidateId, ConsensusRoundId, ScheduleCandidate, ScheduleContentHash},
    quorum::schedule::ScheduleKind,
  },
};

pub trait ScheduleCandidateRepository: Send + Sync {
  /// Returns the existing or newly created candidate for this round and content hash.
  /// Concurrent submissions of identical content resolve to the same candidate.
  fn find_or_create_candidate(
    &self,
    candidate: NewScheduleCandidate,
  ) -> impl Future<Output = DatabaseResult<ScheduleCandidate>> + Send;

  fn find_or_create_candidate_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    candidate: NewScheduleCandidate,
  ) -> impl Future<Output = DatabaseResult<ScheduleCandidate>> + Send;

  fn find_candidate(
    &self,
    id: CandidateId,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleCandidate>>> + Send;

  fn find_candidate_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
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
    find_candidate_on(&self.0, id).await
  }

  async fn find_candidate_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    id: CandidateId,
  ) -> DatabaseResult<Option<ScheduleCandidate>> {
    find_candidate_on(&mut **tx, id).await
  }

  async fn find_candidate_by_hash(
    &self,
    round_id: ConsensusRoundId,
    content_hash: &ScheduleContentHash,
  ) -> DatabaseResult<Option<ScheduleCandidate>> {
    find_candidate_by_hash_on(&self.0, round_id, content_hash).await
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
    let mut connection = self.0.acquire().await?;
    find_or_create_candidate_on(&mut connection, candidate).await
  }

  async fn find_or_create_candidate_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    candidate: NewScheduleCandidate,
  ) -> DatabaseResult<ScheduleCandidate> {
    find_or_create_candidate_on(tx, candidate).await
  }
}

async fn find_candidate_by_hash_on(
  executor: impl PgExecutor<'_>,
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
  .fetch_optional(executor)
  .await?;
  Ok(row.map(TryInto::try_into).transpose()?)
}

async fn find_candidate_on(
  executor: impl PgExecutor<'_>,
  id: CandidateId,
) -> DatabaseResult<Option<ScheduleCandidate>> {
  let row = query_as::<Postgres, ScheduleCandidateRow>(
    r#"
      SELECT id, round_id, content_hash, normalization_version, payload, entry_count, created_at
      FROM schedule_candidates
      WHERE id = $1
      "#,
  )
  .bind(id.0)
  .fetch_optional(executor)
  .await?;
  Ok(row.map(TryInto::try_into).transpose()?)
}

async fn find_or_create_candidate_on(
  connection: &mut PgConnection,
  candidate: NewScheduleCandidate,
) -> DatabaseResult<ScheduleCandidate> {
  if let Some(existing) = find_candidate_by_hash_on(
    &mut *connection,
    candidate.round_id,
    &candidate.content_hash,
  )
  .await?
  {
    return Ok(existing);
  }

  if !candidate.payload.entries.is_empty() {
    let schedule_kind =
      query_scalar::<_, ScheduleKind>("SELECT schedule_kind FROM consensus_rounds WHERE id = $1")
        .bind(candidate.round_id.0)
        .fetch_one(&mut *connection)
        .await?;
    candidate.payload.validate_event_types(schedule_kind)?;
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
  .execute(&mut *connection)
  .await?;

  if result.rows_affected() == 0 {
    return find_candidate_by_hash_on(connection, candidate.round_id, &candidate.content_hash)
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
