use chrono::{DateTime, Utc};
use sqlx::{Postgres, QueryBuilder, Transaction, query, query_as};

use crate::{
  common::PaginatedResult,
  db::{
    Database, DatabaseResult,
    models::quorum::consensus::round::{
      ConsensusRoundFilters, ConsensusRoundListQuery, ConsensusRoundListRow, ConsensusRoundRow,
      ConsensusRoundSortField, ConsensusRoundSorting, NewConsensusRound,
    },
    repositories::quorum::ConsensusPolicyRepository,
  },
  domain::{
    error::{DomainError, DomainResult},
    quorum::contributor::{
      ConsensusResolution, ConsensusRound, ConsensusRoundId, ConsensusRoundStatus, ScheduleKind,
    },
    schedule::date_override::SortDirection,
  },
};

pub trait ConsensusRoundRepository: Send + Sync {
  /// Creates an open round with an existing policy and derives its deadlines from that policy.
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
    tx: &mut Transaction<'_, Postgres>,
    id: ConsensusRoundId,
  ) -> impl Future<Output = DatabaseResult<Option<ConsensusRound>>> + Send;

  fn finalize_round(
    &self,
    id: ConsensusRoundId,
    finalization: ConsensusResolution,
  ) -> impl Future<Output = DatabaseResult<Option<ConsensusRound>>> + Send;
}

fn apply_filters(query: &mut QueryBuilder<Postgres>, filters: &ConsensusRoundFilters) {
  if let Some(schedule_kind) = filters.schedule_kind {
    query
      .push(" AND schedule_kind = ")
      .push_bind(schedule_kind.to_string());
  }

  if let Some(status) = filters.status {
    query.push(" AND status = ").push_bind(status.to_string());
  }
}

impl ConsensusRoundRepository for Database {
  async fn find_round(&self, id: ConsensusRoundId) -> DatabaseResult<Option<ConsensusRound>> {
    let row = query_as::<_, ConsensusRoundRow>(
      r#"
      SELECT
        cr.id AS round_id,
        cr.schedule_kind::text AS schedule_kind,
        cr.status::text AS status,
        cr.opened_at,
        cr.min_close_at,
        cr.expires_at,
        cr.closed_at,
        cr.winning_candidate_id,
        cr.resolution::text AS resolution,
        cr.normalization_version,
        cr.result,
        cp.id,
        cp.min_duration_micros,
        cp.max_duration_micros,
        cp.min_contributors,
        cp.min_winning_votes,
        cp.min_agreement_bps
      FROM consensus_rounds AS cr
      JOIN consensus_policies AS cp 
        ON cp.id = cr.policy_id
      WHERE cr.id = $1
      "#,
    )
    .bind(id.0)
    .fetch_optional(&self.0)
    .await?;

    row.map(|row| Ok(row.try_into()?)).transpose()
  }

  async fn list_rounds(
    &self,
    query: ConsensusRoundListQuery,
  ) -> DatabaseResult<PaginatedResult<ConsensusRound>> {
    let filters = query.filters;

    let ConsensusRoundSorting { field, direction } = query.sorting;

    let pagination = query.pagination;

    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      SELECT
        cr.id AS round_id,
        cr.schedule_kind::text AS schedule_kind,
        cr.status::text AS status,
        cr.opened_at,
        cr.min_close_at,
        cr.expires_at,
        cr.closed_at,
        cr.winning_candidate_id,
        cr.resolution::text AS resolution,
        cr.normalization_version,
        cr.result,
        cp.id,
        cp.min_duration_micros,
        cp.max_duration_micros,
        cp.min_contributors,
        cp.min_winning_votes,
        cp.min_agreement_bps,
        COUNT(*) OVER() AS total
      FROM consensus_rounds AS cr
      JOIN consensus_policies AS cp 
        ON cp.id = cr.policy_id
      WHERE TRUE
      "#,
    );

    apply_filters(&mut query, &filters);

    query.push(format!(
      " ORDER BY {} {}",
      match field {
        ConsensusRoundSortField::ExpiresAt => "expires_at",
        ConsensusRoundSortField::OpenedAt => "opened_at",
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
      .build_query_as::<ConsensusRoundListRow>()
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

    let rows: Vec<ConsensusRoundRow> = rows.into_iter().map(|row| row.round).collect();

    let rounds = rows
      .into_iter()
      .map(TryInto::try_into)
      .collect::<DomainResult<Vec<ConsensusRound>>>()?;

    Ok(PaginatedResult {
      items: rounds,
      total,
      page: pagination.page,
      per_page: pagination.per_page,
    })
  }

  async fn find_active_round(&self, kind: ScheduleKind) -> DatabaseResult<Option<ConsensusRound>> {
    let row = query_as::<_, ConsensusRoundRow>(
      r#"
      SELECT
        cr.id AS round_id,
        cr.schedule_kind::text AS schedule_kind,
        cr.status::text AS status,
        cr.opened_at,
        cr.min_close_at,
        cr.expires_at,
        cr.closed_at,
        cr.winning_candidate_id,
        cr.resolution::text AS resolution,
        cr.normalization_version,
        cr.result,
        cp.id,
        cp.min_duration_micros,
        cp.max_duration_micros,
        cp.min_contributors,
        cp.min_winning_votes,
        cp.min_agreement_bps
      FROM consensus_rounds AS cr
      JOIN consensus_policies AS cp 
        ON cp.id = cr.policy_id
      WHERE cr.schedule_kind = $1
        AND cr.status = $2
      "#,
    )
    .bind(kind.to_string())
    .bind(ConsensusRoundStatus::Open.to_string())
    .fetch_optional(&self.0)
    .await?;

    row.map(|row| Ok(row.try_into()?)).transpose()
  }

  async fn find_latest_round(&self, kind: ScheduleKind) -> DatabaseResult<Option<ConsensusRound>> {
    let row = query_as::<_, ConsensusRoundRow>(
      r#"
      SELECT
        cr.id AS round_id,
        cr.schedule_kind::text AS schedule_kind,
        CASE WHEN cr.closed_at IS NULL THEN 'open' ELSE 'closed' END AS status,
        cr.opened_at,
        cr.min_close_at,
        cr.expires_at,
        cr.closed_at,
        cr.winning_candidate_id,
        CASE
          WHEN cr.status = 'expired' AND cr.resolution IS NULL THEN 'no_quorum'
          ELSE cr.resolution::text
        END AS resolution,
        cr.normalization_version,
        cr.result,
        cp.id,
        cp.min_duration_micros,
        cp.max_duration_micros,
        cp.min_contributors,
        cp.min_winning_votes,
        cp.min_agreement_bps
      FROM consensus_rounds AS cr
      JOIN consensus_policies AS cp
        ON cp.id = cr.policy_id
      WHERE cr.schedule_kind = $1::text::schedule_kind
      ORDER BY cr.opened_at DESC, cr.id DESC
      LIMIT 1
      "#,
    )
    .bind(kind.to_string())
    .fetch_optional(&self.0)
    .await?;

    row.map(|row| Ok(row.try_into()?)).transpose()
  }

  async fn find_round_for_update(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    id: ConsensusRoundId,
  ) -> DatabaseResult<Option<ConsensusRound>> {
    let row = query_as::<_, ConsensusRoundRow>(
      r#"
      SELECT
        cr.id AS round_id,
        cr.schedule_kind::text AS schedule_kind,
        cr.status::text AS status,
        cr.opened_at,
        cr.min_close_at,
        cr.expires_at,
        cr.closed_at,
        cr.winning_candidate_id,
        cr.resolution::text AS resolution,
        cr.normalization_version,
        cr.result,
        cp.id,
        cp.min_duration_micros,
        cp.max_duration_micros,
        cp.min_contributors,
        cp.min_winning_votes,
        cp.min_agreement_bps
      FROM consensus_rounds AS cr
      JOIN consensus_policies AS cp 
        ON cp.id = cr.policy_id
      WHERE cr.id = $1
      FOR UPDATE
      "#,
    )
    .bind(id.0)
    .fetch_optional(&mut **tx)
    .await?;

    row.map(|row| Ok(row.try_into()?)).transpose()
  }

  async fn list_evaluable_rounds(&self, now: DateTime<Utc>) -> DatabaseResult<Vec<ConsensusRound>> {
    let rows = query_as::<_, ConsensusRoundRow>(
      r#"
      SELECT
        cr.id AS round_id,
        cr.schedule_kind::text AS schedule_kind,
        'open'::text AS status,
        cr.opened_at,
        cr.min_close_at,
        cr.expires_at,
        cr.closed_at,
        cr.winning_candidate_id,
        cr.resolution::text AS resolution,
        cr.normalization_version,
        cr.result,
        cp.id,
        cp.min_duration_micros,
        cp.max_duration_micros,
        cp.min_contributors,
        cp.min_winning_votes,
        cp.min_agreement_bps
      FROM consensus_rounds AS cr
      JOIN consensus_policies AS cp
        ON cp.id = cr.policy_id
      WHERE cr.status = 'collecting'
        AND cr.min_close_at <= $1
      ORDER BY cr.expires_at, cr.id
      "#,
    )
    .bind(now)
    .fetch_all(&self.0)
    .await?;

    let rounds = rows
      .into_iter()
      .map(TryInto::try_into)
      .collect::<DomainResult<Vec<ConsensusRound>>>()?;

    Ok(rounds)
  }

  async fn create_round(&self, round: NewConsensusRound) -> DatabaseResult<ConsensusRound> {
    let normalization_version: i16 = round
      .normalization_version
      .0
      .try_into()
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;

    let policy = self
      .find_policy(round.policy_id)
      .await?
      .ok_or(DomainError::InexistentConsensusPolicy)?;

    let min_close_at = round.opened_at + policy.min_duration;
    let expires_at = round.opened_at + policy.max_duration;

    query(
      r#"
      INSERT INTO consensus_rounds (
        id, schedule_kind, opened_at, policy_id, normalization_version,
        status, min_close_at, expires_at
      ) VALUES (
        $1, $2::text::schedule_kind, $3, $4, $5, 
        $6::text::consensus_round_status, $7, $8
      )
      "#,
    )
    .bind(round.id.0)
    .bind(round.schedule_kind.to_string())
    .bind(round.opened_at)
    .bind(round.policy_id.0)
    .bind(normalization_version)
    .bind(ConsensusRoundStatus::Open.to_string())
    .bind(min_close_at)
    .bind(expires_at)
    .execute(&self.0)
    .await?;

    Ok(ConsensusRound {
      id: round.id,
      schedule_kind: round.schedule_kind,
      opened_at: round.opened_at,
      policy,
      status: ConsensusRoundStatus::Open,
      normalization_version: round.normalization_version,
      min_close_at,
      expires_at,
    })
  }
}
