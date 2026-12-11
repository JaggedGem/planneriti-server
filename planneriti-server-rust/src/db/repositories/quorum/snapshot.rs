use sqlx::{PgExecutor, Postgres, QueryBuilder, Transaction, query_as, types::Json};

use crate::{
  common::PaginatedResult,
  db::{
    Database, DatabaseResult,
    models::quorum::snapshot::{
      NewScheduleSnapshot, ScheduleSnapshotListRow, ScheduleSnapshotRow, ScheduleSnapshotSourceRow,
      SnapshotFilters, SnapshotListQuery,
    },
  },
  domain::{
    error::{DomainError, DomainResult},
    quorum::contributor::{
      NormalizationVersion, ScheduleContentHash, ScheduleKind, ScheduleSnapshot,
      ScheduleSnapshotId, ScheduleSnapshotSource,
    },
    schedule::date_override::SortDirection,
  },
};

/// Stores immutable schedule snapshots.
pub trait ScheduleSnapshotRepository: Send + Sync {
  fn create(
    &self,
    snapshot: NewScheduleSnapshot,
  ) -> impl Future<Output = DatabaseResult<ScheduleSnapshot>> + Send;

  fn create_snapshot_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    snapshot: NewScheduleSnapshot,
  ) -> impl Future<Output = DatabaseResult<ScheduleSnapshot>> + Send;

  fn find_by_id(
    &self,
    id: ScheduleSnapshotId,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleSnapshot>>> + Send;

  /// Returns the most recently created snapshot matching the kind, version, and hash.
  fn find_by_hash(
    &self,
    kind: ScheduleKind,
    normalization_version: NormalizationVersion,
    content_hash: &ScheduleContentHash,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleSnapshot>>> + Send;

  /// Returns the most recently created snapshot for the schedule kind.
  fn find_latest(
    &self,
    kind: ScheduleKind,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleSnapshot>>> + Send;

  fn list(
    &self,
    query: SnapshotListQuery,
  ) -> impl Future<Output = DatabaseResult<PaginatedResult<ScheduleSnapshot>>> + Send;
}

fn apply_filters(query: &mut QueryBuilder<Postgres>, filters: &SnapshotFilters) {
  if let Some(schedule_kind) = filters.schedule_kind {
    query.push(" AND schedule_kind = ").push_bind(schedule_kind);
  }

  if let Some(normalization_version) = filters.normalization_version {
    query
      .push(" AND normalization_version = ")
      .push_bind(i32::from(normalization_version.0));
  }
}

impl ScheduleSnapshotRepository for Database {
  async fn find_by_id(&self, id: ScheduleSnapshotId) -> DatabaseResult<Option<ScheduleSnapshot>> {
    let row = query_as::<_, ScheduleSnapshotRow>(
      r#"
      SELECT id, schedule_kind, round_id, candidate_id, content_hash, 
        normalization_version, payload, source, created_at, verified_by
      FROM schedule_snapshots
      WHERE id = $1
      "#,
    )
    .bind(id.0)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn find_by_hash(
    &self,
    kind: ScheduleKind,
    normalization_version: NormalizationVersion,
    content_hash: &ScheduleContentHash,
  ) -> DatabaseResult<Option<ScheduleSnapshot>> {
    let row = query_as::<_, ScheduleSnapshotRow>(
      r#"
      SELECT id, schedule_kind, round_id, candidate_id, content_hash, 
        normalization_version, payload, source, created_at, verified_by
      FROM schedule_snapshots
      WHERE schedule_kind = $1
        AND normalization_version = $2
        AND content_hash = $3
      ORDER BY created_at DESC, id DESC
      LIMIT 1
      "#,
    )
    .bind(kind)
    .bind(i32::from(normalization_version.0))
    .bind(content_hash.0)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn find_latest(&self, kind: ScheduleKind) -> DatabaseResult<Option<ScheduleSnapshot>> {
    let row = query_as::<_, ScheduleSnapshotRow>(
      r#"
      SELECT id, schedule_kind, round_id, candidate_id, content_hash, 
        normalization_version, payload, source, created_at, verified_by
      FROM schedule_snapshots
      WHERE schedule_kind = $1
      ORDER BY created_at DESC, id DESC
      LIMIT 1
      "#,
    )
    .bind(kind)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn list(
    &self,
    query: SnapshotListQuery,
  ) -> DatabaseResult<PaginatedResult<ScheduleSnapshot>> {
    let filters = query.filters;

    let pagination = query.pagination;

    let sort_direction = query.sort_direction;

    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      SELECT id, schedule_kind, round_id, candidate_id, content_hash, 
        normalization_version, payload, source, created_at, verified_by,
        COUNT(*) OVER() AS total
      FROM schedule_snapshots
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
      .build_query_as::<ScheduleSnapshotListRow>()
      .fetch_all(&self.0)
      .await?;

    let total = match rows.first() {
      Some(row) => u64::try_from(row.total).map_err(|_| DomainError::InvalidTotalNumber)?,
      None => {
        let mut query =
          QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM schedule_snapshots WHERE TRUE");

        apply_filters(&mut query, &filters);

        let count = query.build_query_scalar::<i64>().fetch_one(&self.0).await?;

        u64::try_from(count).map_err(|_| DomainError::InvalidTotalNumber)?
      }
    };

    let rounds = rows
      .into_iter()
      .map(|row| row.snapshot.try_into())
      .collect::<DomainResult<Vec<ScheduleSnapshot>>>()?;

    Ok(PaginatedResult {
      items: rounds,
      total,
      page: pagination.page,
      per_page: pagination.per_page,
    })
  }

  async fn create(&self, snapshot: NewScheduleSnapshot) -> DatabaseResult<ScheduleSnapshot> {
    insert_snapshot(&self.0, snapshot).await
  }

  async fn create_snapshot_in_tx(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    snapshot: NewScheduleSnapshot,
  ) -> DatabaseResult<ScheduleSnapshot> {
    insert_snapshot(&mut **tx, snapshot).await
  }
}

async fn insert_snapshot(
  executor: impl PgExecutor<'_>,
  snapshot: NewScheduleSnapshot,
) -> DatabaseResult<ScheduleSnapshot> {
  snapshot
    .payload
    .validate_event_types(snapshot.schedule_kind)?;

  let (source, round_id, candidate_id, verified_by) = match snapshot.source {
    ScheduleSnapshotSource::Consensus {
      round_id,
      candidate_id,
    } => (
      ScheduleSnapshotSourceRow::Consensus,
      Some(round_id.0),
      Some(candidate_id.0),
      None,
    ),
    ScheduleSnapshotSource::AdminVerified { verified_by } => (
      ScheduleSnapshotSourceRow::AdminVerified,
      None,
      None,
      Some(verified_by.0),
    ),
  };

  let row = query_as::<_, ScheduleSnapshotRow>(
    r#"
      INSERT INTO schedule_snapshots (
        id, schedule_kind, content_hash, normalization_version, 
        payload, source, created_at, round_id, candidate_id, verified_by
      ) VALUES (
        $1, $2, $3, $4, 
        $5, $6, $7, $8, $9, $10
      ) RETURNING id, schedule_kind, round_id, candidate_id, content_hash, 
        normalization_version, payload, source, created_at, verified_by
      "#,
  )
  .bind(snapshot.id.0)
  .bind(snapshot.schedule_kind)
  .bind(snapshot.content_hash.0)
  .bind(i32::from(snapshot.normalization_version.0))
  .bind(Json(snapshot.payload))
  .bind(source)
  .bind(snapshot.created_at)
  .bind(round_id)
  .bind(candidate_id)
  .bind(verified_by)
  .fetch_one(executor)
  .await?;

  Ok(row.try_into()?)
}
