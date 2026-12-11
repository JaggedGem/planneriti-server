use chrono::Utc;
use sqlx::{Postgres, QueryBuilder, Transaction, query_as, query_scalar};
use uuid::Uuid;

use crate::{
  common::PaginatedResult,
  db::{
    Database, DatabaseError, DatabaseResult,
    models::quorum::reputation::{
      ReputationChange, ReputationEventFilters, ReputationEventKindFilter, ReputationEventKindRow,
      ReputationEventListQuery, ReputationEventListRow, ReputationEventRow,
    },
  },
  domain::{
    error::{DomainError, DomainResult},
    quorum::contributor::{
      ConsensusRoundId, ContributorId, ContributorReputation, ReputationEvent,
      ReputationEventActor, ReputationEventId, ReputationEventKind, ScheduleKind,
    },
    schedule::date_override::SortDirection,
  },
};

pub trait ReputationRepository: Send + Sync {
  /// Applies a change under a contributor row lock and records the resulting event
  /// in the same transaction.
  fn apply_change(
    &self,
    change: ReputationChange,
  ) -> impl Future<Output = DatabaseResult<ReputationEvent>> + Send;

  /// Applies the batch in one transaction and acquires contributor locks in a
  /// consistent order.
  fn apply_changes(
    &self,
    changes: Vec<ReputationChange>,
  ) -> impl Future<Output = DatabaseResult<Vec<ReputationEvent>>> + Send;

  fn find_event(
    &self,
    id: ReputationEventId,
  ) -> impl Future<Output = DatabaseResult<Option<ReputationEvent>>> + Send;

  fn list_events(
    &self,
    query: ReputationEventListQuery,
  ) -> impl Future<Output = DatabaseResult<PaginatedResult<ReputationEvent>>> + Send;

  fn find_round_reward(
    &self,
    contributor_id: ContributorId,
    round_id: ConsensusRoundId,
  ) -> impl Future<Output = DatabaseResult<Option<ReputationEvent>>> + Send;

  fn find_last_reward(
    &self,
    contributor_id: ContributorId,
    kind: ScheduleKind,
  ) -> impl Future<Output = DatabaseResult<Option<ReputationEvent>>> + Send;
}

fn apply_filters(query: &mut QueryBuilder<Postgres>, filters: &ReputationEventFilters) {
  if let Some(round_id) = filters.round_id {
    query.push(" AND round_id = ").push_bind(round_id.0);
  }

  if let Some(kind) = filters.kind {
    query.push(" AND kind = ").push_bind(match kind {
      ReputationEventKindFilter::AdministrativeAdjustment => {
        ReputationEventKindRow::AdministrativeAdjustment
      }

      ReputationEventKindFilter::ConsensusAgreement => ReputationEventKindRow::ConsensusAgreement,

      ReputationEventKindFilter::ConsensusDisagreement => {
        ReputationEventKindRow::ConsensusDisagreement
      }

      ReputationEventKindFilter::MaliciousSubmission => ReputationEventKindRow::MaliciousSubmission,
    });
  }

  if let Some(contributor_id) = filters.contributor_id {
    query
      .push(" AND contributor_id = ")
      .push_bind(contributor_id.0);
  }
}

async fn apply_change_in_tx(
  change: ReputationChange,
  tx: &mut Transaction<'_, Postgres>,
) -> DatabaseResult<ReputationEvent> {
  let Some(old_reputation) = query_scalar::<_, i16>(
    r#"
      SELECT reputation
      FROM contributors
      WHERE id = $1
      FOR UPDATE
      "#,
  )
  .bind(change.contributor_id.0)
  .fetch_optional(&mut **tx)
  .await?
  else {
    return Err(DatabaseError::ContributorNotFound);
  };

  let new_reputation = i32::from(old_reputation)
    .saturating_add(change.delta.0)
    .clamp(0, i32::from(ContributorReputation::MAX));
  let effective_delta = new_reputation - i32::from(old_reputation);

  sqlx::query(
    r#"
      UPDATE contributors
        SET reputation = $1
      WHERE id = $2
      "#,
  )
  .bind(new_reputation)
  .bind(change.contributor_id.0)
  .execute(&mut **tx)
  .await?;

  let (event_kind, round_id) = match change.kind {
    ReputationEventKind::AdministrativeAdjustment => {
      (ReputationEventKindRow::AdministrativeAdjustment, None)
    }

    ReputationEventKind::ConsensusAgreement { round_id } => {
      (ReputationEventKindRow::ConsensusAgreement, Some(round_id))
    }

    ReputationEventKind::ConsensusDisagreement { round_id } => (
      ReputationEventKindRow::ConsensusDisagreement,
      Some(round_id),
    ),

    ReputationEventKind::MaliciousSubmission { round_id } => {
      (ReputationEventKindRow::MaliciousSubmission, Some(round_id))
    }
  };

  let created_by = match change.created_by {
    ReputationEventActor::System => None,
    ReputationEventActor::Admin(id) => Some(id),
  };

  let row = query_as::<_, ReputationEventRow>(
    r#"
      INSERT INTO reputation_events (
        id, contributor_id, kind, previous_reputation, delta, 
        new_reputation, reason, created_at, created_by, round_id
      ) VALUES (
        $1, $2, $3, $4, $5,
        $6, $7, $8, $9, $10
      ) RETURNING id, contributor_id, round_id, kind, previous_reputation,
          delta, new_reputation, reason, created_at, created_by
      "#,
  )
  .bind(Uuid::new_v4())
  .bind(change.contributor_id.0)
  .bind(event_kind)
  .bind(old_reputation)
  .bind(effective_delta)
  .bind(new_reputation)
  .bind(change.reason)
  .bind(Utc::now())
  .bind(created_by.map(|val| val.0))
  .bind(round_id.map(|val| val.0))
  .fetch_one(&mut **tx)
  .await?;

  Ok(row.try_into()?)
}

impl ReputationRepository for Database {
  async fn find_event(&self, id: ReputationEventId) -> DatabaseResult<Option<ReputationEvent>> {
    let row = query_as::<_, ReputationEventRow>(
      r#"
      SELECT id, contributor_id, round_id, kind, previous_reputation,
        delta, new_reputation, reason, created_at, created_by
      FROM reputation_events
      WHERE id = $1
      "#,
    )
    .bind(id.0)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn find_last_reward(
    &self,
    contributor_id: ContributorId,
    kind: ScheduleKind,
  ) -> DatabaseResult<Option<ReputationEvent>> {
    let row = query_as::<_, ReputationEventRow>(
      r#"
      SELECT re.id, re.contributor_id, re.round_id, re.kind, re.previous_reputation,
        re.delta, re.new_reputation, re.reason, re.created_at, re.created_by
      FROM reputation_events AS re
      JOIN consensus_rounds AS cr
        ON re.round_id = cr.id
      WHERE re.contributor_id = $1
        AND cr.schedule_kind = $2
        AND re.kind = $3
      ORDER BY re.created_at DESC, re.id DESC
      LIMIT 1
      "#,
    )
    .bind(contributor_id.0)
    .bind(kind)
    .bind(ReputationEventKindRow::ConsensusAgreement)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn find_round_reward(
    &self,
    contributor_id: ContributorId,
    round_id: ConsensusRoundId,
  ) -> DatabaseResult<Option<ReputationEvent>> {
    let row = query_as::<_, ReputationEventRow>(
      r#"
      SELECT id, contributor_id, round_id, kind, previous_reputation,
        delta, new_reputation, reason, created_at, created_by
      FROM reputation_events
      WHERE contributor_id = $1
        AND round_id = $2
        AND kind = $3
      "#,
    )
    .bind(contributor_id.0)
    .bind(round_id.0)
    .bind(ReputationEventKindRow::ConsensusAgreement)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn list_events(
    &self,
    query: ReputationEventListQuery,
  ) -> DatabaseResult<PaginatedResult<ReputationEvent>> {
    let filters = query.filters;

    let sort_direction = query.sort_direction;

    let pagination = query.pagination;

    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      SELECT id, contributor_id, round_id, kind, previous_reputation,
        delta, new_reputation, reason, created_at, created_by,
        COUNT(*) OVER() AS total
      FROM reputation_events
      WHERE TRUE
      "#,
    );

    apply_filters(&mut query, &filters);

    query.push(format!(
      " ORDER BY created_at {}",
      match sort_direction {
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
      .build_query_as::<ReputationEventListRow>()
      .fetch_all(&self.0)
      .await?;

    let total = match rows.first() {
      Some(row) => u64::try_from(row.total).map_err(|_| DomainError::InvalidTotalNumber)?,
      None => {
        let mut query =
          QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM reputation_events WHERE TRUE");

        apply_filters(&mut query, &filters);

        let count = query.build_query_scalar::<i64>().fetch_one(&self.0).await?;

        u64::try_from(count).map_err(|_| DomainError::InvalidTotalNumber)?
      }
    };

    let rows: Vec<ReputationEventRow> = rows.into_iter().map(|row| row.event).collect();

    let events = rows
      .into_iter()
      .map(TryInto::try_into)
      .collect::<DomainResult<Vec<ReputationEvent>>>()?;

    Ok(PaginatedResult {
      items: events,
      total,
      page: pagination.page,
      per_page: pagination.per_page,
    })
  }

  async fn apply_change(&self, change: ReputationChange) -> DatabaseResult<ReputationEvent> {
    let mut tx = self.0.begin().await?;
    let event = apply_change_in_tx(change, &mut tx).await?;
    tx.commit().await?;
    Ok(event)
  }

  async fn apply_changes(
    &self,
    mut changes: Vec<ReputationChange>,
  ) -> DatabaseResult<Vec<ReputationEvent>> {
    let mut tx = self.0.begin().await?;

    changes.sort_by_key(|change| change.contributor_id.0);

    let mut events: Vec<ReputationEvent> = Vec::new();

    for change in changes {
      events.push(apply_change_in_tx(change, &mut tx).await?);
    }

    tx.commit().await?;

    Ok(events)
  }
}
