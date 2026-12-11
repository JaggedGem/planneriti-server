use sqlx::{PgExecutor, Postgres, QueryBuilder, Transaction, query, query_as, query_scalar};

use super::ConsensusRoundRepository;

use crate::{
  common::PaginatedResult,
  db::{
    Database, DatabaseError, DatabaseResult,
    models::quorum::consensus::observation::{
      CandidateVoteSummary, CandidateVoteSummaryRow, NewScheduleObservation, ObservationFilters,
      ObservationListQuery, ObservationSortField, ObservationSorting, ScheduleObservationListRow,
      ScheduleObservationRow,
    },
  },
  domain::{
    error::{DomainError, DomainResult},
    quorum::contributor::{
      CandidateId, ConsensusRoundId, ConsensusRoundStatus, ContributorId, ObservationId,
      ObservationInvalidation, ObservationRequestId, ScheduleObservation,
    },
    schedule::date_override::SortDirection,
  },
};

pub trait ScheduleObservationRepository: Send + Sync {
  fn create_observation(
    &self,
    observation: NewScheduleObservation,
  ) -> impl Future<Output = DatabaseResult<ScheduleObservation>> + Send;

  /// Locks the round and writes a vote in the caller's transaction.
  fn create_observation_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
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

  fn find_contributor_observation_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    round_id: ConsensusRoundId,
    contributor_id: ContributorId,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleObservation>>> + Send;

  fn find_observation_by_request(
    &self,
    contributor_id: ContributorId,
    request_id: ObservationRequestId,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleObservation>>> + Send;

  fn find_observation_by_request_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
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

  /// Read the tally after locking the round if it will be used to decide finalization.
  fn aggregate_votes_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    round_id: ConsensusRoundId,
  ) -> impl Future<Output = DatabaseResult<Vec<CandidateVoteSummary>>> + Send;

  /// Counts accepted rounds where the contributor has a valid observation for the winner.
  fn count_successful_rounds(
    &self,
    contributor_id: ContributorId,
  ) -> impl Future<Output = DatabaseResult<u64>> + Send;
}

fn apply_filters(query: &mut QueryBuilder<Postgres>, filters: &ObservationFilters) {
  if let Some(round_id) = filters.round_id {
    query.push(" AND round_id = ").push_bind(round_id.0);
  }

  if let Some(candidate_id) = filters.candidate_id {
    query.push(" AND candidate_id = ").push_bind(candidate_id.0);
  }

  if let Some(contributor_id) = filters.contributor_id {
    query
      .push(" AND contributor_id = ")
      .push_bind(contributor_id.0);
  }

  if let Some(is_invalidated) = filters.is_invalidated {
    query.push(if is_invalidated {
      " AND invalidated_at IS NOT NULL"
    } else {
      " AND invalidated_at IS NULL"
    });
  }
}

impl ScheduleObservationRepository for Database {
  async fn find_observation(
    &self,
    id: ObservationId,
  ) -> DatabaseResult<Option<ScheduleObservation>> {
    let row = query_as::<_, ScheduleObservationRow>(
      r#"
      SELECT id, round_id, candidate_id, contributor_id, request_id, request_hash,
        voting_weight, is_established, observed_at, submitted_at, invalidated_at, invalidation_reason
      FROM schedule_observations
      WHERE id = $1
      "#,
    )
    .bind(id.0)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn invalidate_observation(
    &self,
    id: ObservationId,
    invalidation: ObservationInvalidation,
  ) -> DatabaseResult<Option<ScheduleObservation>> {
    let mut tx = self.0.begin().await?;
    let round = query(
      r#"
      SELECT cr.id
      FROM consensus_rounds cr
      JOIN schedule_observations obs ON obs.round_id = cr.id
      WHERE obs.id = $1
      FOR NO KEY UPDATE OF cr
      "#,
    )
    .bind(id.0)
    .fetch_optional(&mut *tx)
    .await?;
    if round.is_none() {
      return Ok(None);
    }

    let row = query_as::<_, ScheduleObservationRow>(
      r#"
      UPDATE schedule_observations
        SET invalidated_at = $1, invalidation_reason = $2
      WHERE id = $3
      RETURNING id, round_id, candidate_id, contributor_id, request_id, request_hash,
        voting_weight, is_established, observed_at, submitted_at, invalidated_at, invalidation_reason
      "#,
    )
    .bind(invalidation.invalidated_at)
    .bind(invalidation.reason.as_str())
    .bind(id.0)
    .fetch_optional(&mut *tx)
    .await?;

    let observation = row.map(ScheduleObservation::try_from).transpose()?;
    tx.commit().await?;
    Ok(observation)
  }

  async fn find_contributor_observation(
    &self,
    round_id: ConsensusRoundId,
    contributor_id: ContributorId,
  ) -> DatabaseResult<Option<ScheduleObservation>> {
    find_contributor_observation_on(&self.0, round_id, contributor_id).await
  }

  async fn find_contributor_observation_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    round_id: ConsensusRoundId,
    contributor_id: ContributorId,
  ) -> DatabaseResult<Option<ScheduleObservation>> {
    find_contributor_observation_on(&mut **tx, round_id, contributor_id).await
  }

  async fn find_observation_by_request(
    &self,
    contributor_id: ContributorId,
    request_id: ObservationRequestId,
  ) -> DatabaseResult<Option<ScheduleObservation>> {
    find_observation_by_request_on(&self.0, contributor_id, request_id).await
  }

  async fn find_observation_by_request_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    contributor_id: ContributorId,
    request_id: ObservationRequestId,
  ) -> DatabaseResult<Option<ScheduleObservation>> {
    find_observation_by_request_on(&mut **tx, contributor_id, request_id).await
  }

  async fn list_candidate_observations(
    &self,
    candidate_id: CandidateId,
  ) -> DatabaseResult<Vec<ScheduleObservation>> {
    let rows = query_as::<_, ScheduleObservationRow>(
      r#"
      SELECT id, round_id, candidate_id, contributor_id, request_id, request_hash,
        voting_weight, is_established, observed_at, submitted_at, invalidated_at, invalidation_reason
      FROM schedule_observations
      WHERE candidate_id = $1
      "#,
    )
    .bind(candidate_id.0)
    .fetch_all(&self.0)
    .await?;

    Ok(
      rows
        .into_iter()
        .map(TryInto::try_into)
        .collect::<DomainResult<Vec<ScheduleObservation>>>()?,
    )
  }

  async fn list_observations(
    &self,
    query: ObservationListQuery,
  ) -> DatabaseResult<PaginatedResult<ScheduleObservation>> {
    let filters = query.filters;

    let ObservationSorting { field, direction } = query.sorting;

    let pagination = query.pagination;

    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      SELECT id, round_id, candidate_id, contributor_id, request_id, request_hash,
        voting_weight, is_established, observed_at, submitted_at, invalidated_at, invalidation_reason,
        COUNT(*) OVER() AS total
      FROM schedule_observations
      WHERE TRUE
      "#,
    );

    apply_filters(&mut query, &filters);

    query.push(format!(
      " ORDER BY {} {}",
      match field {
        ObservationSortField::ObservedAt => "observed_at",
        ObservationSortField::SubmittedAt => "submitted_at",
      },
      match direction {
        SortDirection::Asc => "ASC",
        SortDirection::Desc => "DESC",
      }
    ));

    query
      .push(" OFFSET ")
      .push_bind(pagination.offset())
      .push(" LIMIT ")
      .push_bind(pagination.limit());

    let rows = query
      .build_query_as::<ScheduleObservationListRow>()
      .fetch_all(&self.0)
      .await?;

    let total = match rows.first() {
      Some(row) => u64::try_from(row.total).map_err(|_| DomainError::InvalidTotalNumber)?,
      None => {
        let mut query =
          QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM schedule_observations WHERE TRUE");

        apply_filters(&mut query, &filters);

        let count = query.build_query_scalar::<i64>().fetch_one(&self.0).await?;

        u64::try_from(count).map_err(|_| DomainError::InvalidTotalNumber)?
      }
    };

    let rows: Vec<ScheduleObservationRow> = rows.into_iter().map(|row| row.observation).collect();

    let observations = rows
      .into_iter()
      .map(TryInto::try_into)
      .collect::<DomainResult<Vec<ScheduleObservation>>>()?;

    Ok(PaginatedResult {
      items: observations,
      total,
      page: pagination.page,
      per_page: pagination.per_page,
    })
  }

  async fn create_observation(
    &self,
    observation: NewScheduleObservation,
  ) -> DatabaseResult<ScheduleObservation> {
    let mut tx = self.0.begin().await?;
    let observation = self.create_observation_in_tx(&mut tx, observation).await?;
    tx.commit().await?;
    Ok(observation)
  }

  async fn create_observation_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    observation: NewScheduleObservation,
  ) -> DatabaseResult<ScheduleObservation> {
    let round = self
      .find_round_for_update(tx, observation.round_id)
      .await?
      .ok_or(DatabaseError::ConsensusRoundNotOpen)?;
    if !matches!(round.status, ConsensusRoundStatus::Open)
      || observation.submitted_at < round.opened_at
      || observation.submitted_at >= round.expires_at
    {
      return Err(DatabaseError::ConsensusRoundNotOpen);
    }
    insert_observation(&mut **tx, observation).await
  }

  async fn aggregate_votes(
    &self,
    round_id: ConsensusRoundId,
  ) -> DatabaseResult<Vec<CandidateVoteSummary>> {
    aggregate_votes_on(&self.0, round_id).await
  }

  async fn aggregate_votes_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    round_id: ConsensusRoundId,
  ) -> DatabaseResult<Vec<CandidateVoteSummary>> {
    aggregate_votes_on(&mut **tx, round_id).await
  }

  async fn count_successful_rounds(&self, contributor_id: ContributorId) -> DatabaseResult<u64> {
    let count = query_scalar::<_, i64>(
      r#"
      SELECT COUNT(*) AS count
      FROM schedule_observations obs
      JOIN consensus_rounds cr ON obs.round_id = cr.id
      WHERE obs.contributor_id = $1
        AND cr.status = 'accepted'
        AND obs.candidate_id = cr.winning_candidate_id
        AND obs.invalidated_at IS NULL
      "#,
    )
    .bind(contributor_id.0)
    .fetch_one(&self.0)
    .await?;

    Ok(
      count
        .try_into()
        .map_err(|source| DomainError::InvalidNumberConversion { source })?,
    )
  }
}

async fn find_contributor_observation_on(
  executor: impl PgExecutor<'_>,
  round_id: ConsensusRoundId,
  contributor_id: ContributorId,
) -> DatabaseResult<Option<ScheduleObservation>> {
  let row = query_as::<_, ScheduleObservationRow>(
      r#"
      SELECT id, round_id, candidate_id, contributor_id, request_id, request_hash,
        voting_weight, is_established, observed_at, submitted_at, invalidated_at, invalidation_reason
      FROM schedule_observations
      WHERE round_id = $1 AND contributor_id = $2
      "#,
    )
    .bind(round_id.0)
    .bind(contributor_id.0)
    .fetch_optional(executor)
    .await?;
  Ok(row.map(TryInto::try_into).transpose()?)
}

async fn find_observation_by_request_on(
  executor: impl PgExecutor<'_>,
  contributor_id: ContributorId,
  request_id: ObservationRequestId,
) -> DatabaseResult<Option<ScheduleObservation>> {
  let row = query_as::<_, ScheduleObservationRow>(
      r#"
      SELECT id, round_id, candidate_id, contributor_id, request_id, request_hash,
        voting_weight, is_established, observed_at, submitted_at, invalidated_at, invalidation_reason
      FROM schedule_observations
      WHERE contributor_id = $1 AND request_id = $2
      "#,
    )
    .bind(contributor_id.0)
    .bind(request_id.0)
    .fetch_optional(executor)
    .await?;
  Ok(row.map(TryInto::try_into).transpose()?)
}

async fn insert_observation(
  executor: impl PgExecutor<'_>,
  observation: NewScheduleObservation,
) -> DatabaseResult<ScheduleObservation> {
  let NewScheduleObservation {
    id,
    round_id,
    candidate_id,
    contributor_id,
    request_id,
    request_hash,
    voting_power,
    observed_at,
    submitted_at,
  } = observation;

  let voting_weight = i16::try_from(voting_power.weight.0)
    .map_err(|source| DomainError::InvalidNumberConversion { source })?;

  query(
    r#"
    INSERT INTO schedule_observations (
      id, round_id, candidate_id, contributor_id, request_id, request_hash,
        voting_weight, is_established, observed_at, submitted_at
    ) VALUES (
      $1, $2, $3, $4, $5, $6, $7, $8, $9, $10
    )
    "#,
  )
  .bind(id.0)
  .bind(round_id.0)
  .bind(candidate_id.0)
  .bind(contributor_id.0)
  .bind(request_id.0)
  .bind(request_hash.0)
  .bind(voting_weight)
  .bind(voting_power.is_established)
  .bind(observed_at)
  .bind(submitted_at)
  .execute(executor)
  .await?;

  Ok(ScheduleObservation {
    id,
    round_id,
    candidate_id,
    contributor_id,
    request_id,
    request_hash,
    voting_power,
    observed_at,
    submitted_at,
    invalidation: None,
  })
}

async fn aggregate_votes_on(
  executor: impl PgExecutor<'_>,
  round_id: ConsensusRoundId,
) -> DatabaseResult<Vec<CandidateVoteSummary>> {
  let rows = query_as::<_, CandidateVoteSummaryRow>(
    r#"
      SELECT
        candidate_id,
        COUNT(*) AS contributor_count,
        COUNT(*) FILTER (WHERE is_established) AS established_count,
        SUM(voting_weight) AS total_weight
      FROM schedule_observations
      WHERE round_id = $1
        AND invalidated_at IS NULL
        AND voting_weight > 0
      GROUP BY candidate_id
      "#,
  )
  .bind(round_id.0)
  .fetch_all(executor)
  .await?;

  let summaries = rows
    .into_iter()
    .map(|row| -> DomainResult<CandidateVoteSummary> {
      Ok(CandidateVoteSummary {
        candidate_id: CandidateId(row.candidate_id),
        contributor_count: row
          .contributor_count
          .try_into()
          .map_err(|source| DomainError::InvalidNumberConversion { source })?,
        established_count: row
          .established_count
          .try_into()
          .map_err(|source| DomainError::InvalidNumberConversion { source })?,
        total_weight: row
          .total_weight
          .try_into()
          .map_err(|source| DomainError::InvalidNumberConversion { source })?,
      })
    })
    .collect::<DomainResult<Vec<_>>>()?;

  Ok(summaries)
}
