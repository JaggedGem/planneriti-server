use chrono::{DateTime, Utc};
use sqlx::{Executor, Postgres, QueryBuilder, Transaction, query, query_as};

use crate::{
  common::PaginatedResult,
  db::{
    Database, DatabaseResult,
    models::quorum::publication::{
      NewSchedulePublication, PublicationFilters, PublicationListQuery, PublicationSortField,
      PublishedSchedule, PublishedScheduleRow, SchedulePublicationListRow,
      SchedulePublicationReasonRow, SchedulePublicationRow,
    },
  },
  domain::{
    error::{DomainError, DomainResult},
    quorum::contributor::{
      ScheduleKind, SchedulePublication, SchedulePublicationActor, SchedulePublicationId,
      SchedulePublicationReason,
    },
    schedule::date_override::SortDirection,
  },
};

pub trait SchedulePublicationRepository: Send + Sync {
  /// Creates an active publication for a kind without a current publication.
  fn create(
    &self,
    publication: NewSchedulePublication,
  ) -> impl Future<Output = DatabaseResult<SchedulePublication>> + Send;

  /// Supersedes any current publication at the new publication's `published_at`
  /// and creates the replacement in the same transaction.
  fn replace_current(
    &self,
    publication: NewSchedulePublication,
  ) -> impl Future<Output = DatabaseResult<SchedulePublication>> + Send;

  fn replace_current_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    publication: NewSchedulePublication,
  ) -> impl Future<Output = DatabaseResult<SchedulePublication>> + Send;

  fn find_by_id(
    &self,
    id: SchedulePublicationId,
  ) -> impl Future<Output = DatabaseResult<Option<SchedulePublication>>> + Send;

  fn find_current(
    &self,
    kind: ScheduleKind,
  ) -> impl Future<Output = DatabaseResult<Option<SchedulePublication>>> + Send;

  fn find_current_with_snapshot(
    &self,
    kind: ScheduleKind,
  ) -> impl Future<Output = DatabaseResult<Option<PublishedSchedule>>> + Send;

  fn supersede_current(
    &self,
    kind: ScheduleKind,
    superseded_at: DateTime<Utc>,
  ) -> impl Future<Output = DatabaseResult<Option<SchedulePublication>>> + Send;

  fn list_history(
    &self,
    query: PublicationListQuery,
  ) -> impl Future<Output = DatabaseResult<PaginatedResult<SchedulePublication>>> + Send;
}

fn apply_filters(query: &mut QueryBuilder<Postgres>, filters: &PublicationFilters) {
  if let Some(kind) = filters.schedule_kind {
    query.push(" AND schedule_kind = ").push_bind(kind);
  }

  if let Some(snapshot_id) = filters.snapshot_id {
    query.push(" AND snapshot_id = ").push_bind(snapshot_id.0);
  }

  match filters.is_active {
    Some(true) => query.push(" AND superseded_at IS NULL"),
    Some(false) => query.push(" AND superseded_at IS NOT NULL"),
    None => query,
  };
}

async fn insert_publication(
  executor: impl Executor<'_, Database = Postgres>,
  publication: NewSchedulePublication,
) -> DatabaseResult<SchedulePublication> {
  let (reason, round_id) = match publication.reason {
    SchedulePublicationReason::InitialPublication => {
      (SchedulePublicationReasonRow::InitialPublication, None)
    }
    SchedulePublicationReason::ConsensusAccepted { round_id } => (
      SchedulePublicationReasonRow::ConsensusAccepted,
      Some(round_id.0),
    ),
    SchedulePublicationReason::AdminOverride => (SchedulePublicationReasonRow::AdminOverride, None),
    SchedulePublicationReason::AdminCorrection => {
      (SchedulePublicationReasonRow::AdminCorrection, None)
    }
    SchedulePublicationReason::Rollback => (SchedulePublicationReasonRow::Rollback, None),
  };
  let published_by = match publication.published_by {
    SchedulePublicationActor::System => None,
    SchedulePublicationActor::Admin(admin_id) => Some(admin_id.0),
  };

  let row = query_as::<_, SchedulePublicationRow>(
    r#"
    INSERT INTO schedule_publications (
      id, schedule_kind, snapshot_id, round_id, reason, published_at, verified_at, published_by
    ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
    RETURNING id, schedule_kind, snapshot_id, round_id, reason, published_at,
      verified_at, superseded_at, published_by
    "#,
  )
  .bind(publication.id.0)
  .bind(publication.schedule_kind)
  .bind(publication.snapshot_id.0)
  .bind(round_id)
  .bind(reason)
  .bind(publication.published_at)
  .bind(publication.verified_at)
  .bind(published_by)
  .fetch_one(executor)
  .await?;

  Ok(row.try_into()?)
}

async fn mark_current_superseded(
  executor: impl Executor<'_, Database = Postgres>,
  kind: ScheduleKind,
  superseded_at: DateTime<Utc>,
) -> DatabaseResult<Option<SchedulePublication>> {
  let row = query_as::<_, SchedulePublicationRow>(
    r#"
    UPDATE schedule_publications
    SET superseded_at = $2
    WHERE schedule_kind = $1 AND superseded_at IS NULL
    RETURNING id, schedule_kind, snapshot_id, round_id, reason, published_at,
      verified_at, superseded_at, published_by
    "#,
  )
  .bind(kind)
  .bind(superseded_at)
  .fetch_optional(executor)
  .await?;

  Ok(row.map(TryInto::try_into).transpose()?)
}

async fn lock_publications(
  tx: &mut Transaction<'_, Postgres>,
  kind: ScheduleKind,
) -> DatabaseResult<()> {
  let key = match kind {
    ScheduleKind::Exam => 1_i32,
    ScheduleKind::Thesis => 2_i32,
  };
  // The lock also covers the first publication, when there is no row to lock.
  query("SELECT pg_advisory_xact_lock($1, $2)")
    .bind(i32::from_be_bytes(*b"PLAN"))
    .bind(key)
    .execute(&mut **tx)
    .await?;
  Ok(())
}

impl SchedulePublicationRepository for Database {
  async fn create(
    &self,
    publication: NewSchedulePublication,
  ) -> DatabaseResult<SchedulePublication> {
    let mut tx = self.0.begin().await?;
    lock_publications(&mut tx, publication.schedule_kind).await?;
    let publication = insert_publication(&mut *tx, publication).await?;
    tx.commit().await?;
    Ok(publication)
  }

  async fn replace_current(
    &self,
    publication: NewSchedulePublication,
  ) -> DatabaseResult<SchedulePublication> {
    let mut tx = self.0.begin().await?;
    let replacement = self.replace_current_in_tx(&mut tx, publication).await?;
    tx.commit().await?;

    Ok(replacement)
  }

  async fn replace_current_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    publication: NewSchedulePublication,
  ) -> DatabaseResult<SchedulePublication> {
    lock_publications(tx, publication.schedule_kind).await?;
    mark_current_superseded(
      &mut **tx,
      publication.schedule_kind,
      publication.published_at,
    )
    .await?;
    insert_publication(&mut **tx, publication).await
  }

  async fn find_by_id(
    &self,
    id: SchedulePublicationId,
  ) -> DatabaseResult<Option<SchedulePublication>> {
    let row = query_as::<_, SchedulePublicationRow>(
      r#"
      SELECT id, schedule_kind, snapshot_id, round_id, reason, published_at,
        verified_at, superseded_at, published_by
      FROM schedule_publications
      WHERE id = $1
      "#,
    )
    .bind(id.0)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn find_current(&self, kind: ScheduleKind) -> DatabaseResult<Option<SchedulePublication>> {
    let row = query_as::<_, SchedulePublicationRow>(
      r#"
      SELECT id, schedule_kind, snapshot_id, round_id, reason, published_at,
        verified_at, superseded_at, published_by
      FROM schedule_publications
      WHERE schedule_kind = $1 AND superseded_at IS NULL
      "#,
    )
    .bind(kind)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn find_current_with_snapshot(
    &self,
    kind: ScheduleKind,
  ) -> DatabaseResult<Option<PublishedSchedule>> {
    let row = query_as::<_, PublishedScheduleRow>(
      r#"
      SELECT p.id, p.schedule_kind, p.snapshot_id, p.round_id, p.reason, p.published_at,
        p.verified_at, p.superseded_at, p.published_by, s.round_id AS snapshot_round_id,
        s.candidate_id, s.content_hash, s.normalization_version, s.payload, s.source,
        s.created_at, s.verified_by
      FROM schedule_publications AS p
      JOIN schedule_snapshots AS s ON s.schedule_kind = p.schedule_kind AND s.id = p.snapshot_id
      WHERE p.schedule_kind = $1 AND p.superseded_at IS NULL
      "#,
    )
    .bind(kind)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn supersede_current(
    &self,
    kind: ScheduleKind,
    superseded_at: DateTime<Utc>,
  ) -> DatabaseResult<Option<SchedulePublication>> {
    let mut tx = self.0.begin().await?;
    lock_publications(&mut tx, kind).await?;
    let publication = mark_current_superseded(&mut *tx, kind, superseded_at).await?;
    tx.commit().await?;
    Ok(publication)
  }

  async fn list_history(
    &self,
    query: PublicationListQuery,
  ) -> DatabaseResult<PaginatedResult<SchedulePublication>> {
    let PublicationListQuery {
      filters,
      pagination,
      sorting,
    } = query;
    let field = match sorting.field {
      PublicationSortField::PublishedAt => "published_at",
      PublicationSortField::VerifiedAt => "verified_at",
    };
    let direction = match sorting.direction {
      SortDirection::Asc => "ASC",
      SortDirection::Desc => "DESC",
    };

    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      SELECT id, schedule_kind, snapshot_id, round_id, reason, published_at,
        verified_at, superseded_at, published_by, COUNT(*) OVER() AS total
      FROM schedule_publications
      WHERE TRUE
      "#,
    );
    apply_filters(&mut query, &filters);
    query
      .push(format!(" ORDER BY {field} {direction}, id {direction}"))
      .push(" OFFSET ")
      .push_bind(pagination.offset())
      .push(" LIMIT ")
      .push_bind(pagination.limit());

    let rows = query
      .build_query_as::<SchedulePublicationListRow>()
      .fetch_all(&self.0)
      .await?;

    let total = match rows.first() {
      Some(row) => row.total,
      None => {
        let mut query =
          QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM schedule_publications WHERE TRUE");
        apply_filters(&mut query, &filters);
        query.build_query_scalar::<i64>().fetch_one(&self.0).await?
      }
    };
    let total = u64::try_from(total).map_err(|_| DomainError::InvalidTotalNumber)?;
    let items = rows
      .into_iter()
      .map(|row| row.publication.try_into())
      .collect::<DomainResult<Vec<_>>>()?;

    Ok(PaginatedResult {
      items,
      total,
      page: pagination.page,
      per_page: pagination.per_page,
    })
  }
}
