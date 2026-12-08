use sqlx::{Postgres, query, query_as, types::Json};

use crate::{
  db::{
    Database, DatabaseError, DatabaseResult,
    models::quorum::consensus::candidate::{NewScheduleCandidate, ScheduleCandidateRow},
  },
  domain::{
    error::DomainError,
    quorum::contributor::{
      CandidateId, ConsensusRoundId, NormalizationVersion, ScheduleCandidate, ScheduleContentHash,
    },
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
    .bind(id.0.to_string())
    .fetch_optional(&self.0)
    .await?;

    match row {
      None => Ok(None),
      Some(val) => {
        let hash: [u8; 32] = val
          .content_hash
          .try_into()
          .map_err(|_| DomainError::InvalidContentHash)?;

        let normalization_version: u16 = val
          .normalization_version
          .try_into()
          .map_err(|source| DomainError::InvalidNumberConversion { source })?;

        let candidate = ScheduleCandidate {
          id: CandidateId(val.id),
          round_id: ConsensusRoundId(val.round_id),
          content_hash: ScheduleContentHash(hash),
          created_at: val.created_at,
          normalization_version: NormalizationVersion(normalization_version),
          payload: val.payload.0,
        };

        Ok(Some(candidate))
      }
    }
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

    match row {
      None => Ok(None),
      Some(val) => {
        let normalization_version: u16 = val
          .normalization_version
          .try_into()
          .map_err(|source| DomainError::InvalidNumberConversion { source })?;

        let candidate = ScheduleCandidate {
          id: CandidateId(val.id),
          round_id: ConsensusRoundId(val.round_id),
          content_hash: *content_hash,
          created_at: val.created_at,
          normalization_version: NormalizationVersion(normalization_version),
          payload: val.payload.0,
        };

        Ok(Some(candidate))
      }
    }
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

    let candidates = rows
      .into_iter()
      .map(|row| -> Result<ScheduleCandidate, DatabaseError> {
        let hash: [u8; 32] = row
          .content_hash
          .try_into()
          .map_err(|_| DomainError::InvalidContentHash)?;

        let normalization_version: u16 = row
          .normalization_version
          .try_into()
          .map_err(|source| DomainError::InvalidNumberConversion { source })?;

        let candidate = ScheduleCandidate {
          id: CandidateId(row.id),
          round_id: ConsensusRoundId(row.round_id),
          content_hash: ScheduleContentHash(hash),
          created_at: row.created_at,
          normalization_version: NormalizationVersion(normalization_version),
          payload: row.payload.0,
        };

        Ok::<ScheduleCandidate, DatabaseError>(candidate)
      })
      .collect::<DatabaseResult<Vec<_>>>()?;

    Ok(candidates)
  }

  async fn find_or_create_candidate(
    &self,
    candidate: NewScheduleCandidate,
  ) -> DatabaseResult<ScheduleCandidate> {
    if let Some(existing) = self.find_candidate(candidate.id).await? {
      return Ok(existing);
    }

    query(
      r#"
    INSERT INTO schedule_candidates (
      id, round_id, content_hash, normalization_version, 
      payload, entry_count, created_at
    ) VALUES (
      $1, $2, $3, $4, $5, $6, $7
    )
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
