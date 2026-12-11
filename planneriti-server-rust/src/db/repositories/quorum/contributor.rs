use chrono::{DateTime, Utc};
use sqlx::{Postgres, QueryBuilder, Transaction, query, query_as};

use crate::{
  common::PaginatedResult,
  db::{
    Database, DatabaseError, DatabaseResult,
    models::quorum::contributor::{
      AttestationStatusRow, ContributorFilters, ContributorListQuery, ContributorListRow,
      ContributorRow, ContributorSortField, ContributorSorting, ContributorStatusFilter,
      ContributorStatusRow, NewContributor,
    },
  },
  domain::{
    error::{DomainError, DomainResult},
    quorum::contributor::{
      AttestationStatus, Contributor, ContributorId, ContributorPublicKey, ContributorStatus,
    },
    schedule::date_override::SortDirection,
  },
};

pub trait ContributorRepository: Send + Sync {
  /// Creates an active contributor and initializes their last-seen time to the creation time.
  fn create(
    &self,
    contributor: NewContributor,
  ) -> impl Future<Output = DatabaseResult<Contributor>> + Send;

  fn find_by_id(
    &self,
    id: ContributorId,
  ) -> impl Future<Output = DatabaseResult<Option<Contributor>>> + Send;

  /// Serializes changes to the contributor and request checks across rounds.
  fn find_contributor_for_update(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    id: ContributorId,
  ) -> impl Future<Output = DatabaseResult<Option<Contributor>>> + Send;

  fn find_by_public_key(
    &self,
    public_key: &ContributorPublicKey,
  ) -> impl Future<Output = DatabaseResult<Option<Contributor>>> + Send;

  fn list(
    &self,
    query: ContributorListQuery,
  ) -> impl Future<Output = DatabaseResult<PaginatedResult<Contributor>>> + Send;

  fn update_last_seen(
    &self,
    id: ContributorId,
    last_seen_at: DateTime<Utc>,
  ) -> impl Future<Output = DatabaseResult<()>> + Send;

  fn update_attestation(
    &self,
    id: ContributorId,
    status: AttestationStatus,
  ) -> impl Future<Output = DatabaseResult<Contributor>> + Send;

  fn set_status(
    &self,
    id: ContributorId,
    status: ContributorStatus,
  ) -> impl Future<Output = DatabaseResult<Contributor>> + Send;
}

fn apply_filters(query: &mut QueryBuilder<Postgres>, filters: &ContributorFilters) {
  if let Some(status) = filters.status {
    let status: ContributorStatusRow = match status {
      ContributorStatusFilter::Active => ContributorStatusRow::Active,
      ContributorStatusFilter::Blocked => ContributorStatusRow::Blocked,
      ContributorStatusFilter::Suspended => ContributorStatusRow::Suspended,
    };

    query.push(" AND status = ").push_bind(status);
  }
}

impl ContributorRepository for Database {
  async fn find_by_id(&self, id: ContributorId) -> DatabaseResult<Option<Contributor>> {
    let row = query_as::<_, ContributorRow>(
      r#"
      SELECT id, public_key, status, suspended_until, status_reason, reputation,
        attestation_status, attested_at, created_at, last_seen_at
      FROM contributors
      WHERE id = $1
      "#,
    )
    .bind(id.0)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn find_by_public_key(
    &self,
    public_key: &ContributorPublicKey,
  ) -> DatabaseResult<Option<Contributor>> {
    let row = query_as::<_, ContributorRow>(
      r#"
      SELECT id, public_key, status, suspended_until, status_reason, reputation,
        attestation_status, attested_at, created_at, last_seen_at
      FROM contributors
      WHERE public_key = $1
      "#,
    )
    .bind(public_key.0)
    .fetch_optional(&self.0)
    .await?;

    Ok(row.map(TryInto::try_into).transpose()?)
  }

  async fn list(
    &self,
    query: ContributorListQuery,
  ) -> DatabaseResult<PaginatedResult<Contributor>> {
    let filters = query.filters;

    let ContributorSorting { field, direction } = query.sorting;

    let pagination = query.pagination;

    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      SELECT id, public_key, status, suspended_until, status_reason, reputation,
        attestation_status, attested_at, created_at, last_seen_at,
        COUNT(*) OVER() AS total
      FROM contributors
      WHERE TRUE
      "#,
    );

    apply_filters(&mut query, &filters);

    query.push(format!(
      " ORDER BY {} {}",
      match field {
        ContributorSortField::CreatedAt => "created_at",
        ContributorSortField::LastSeenAt => "last_seen_at",
        ContributorSortField::Reputation => "reputation",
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
      .build_query_as::<ContributorListRow>()
      .fetch_all(&self.0)
      .await?;

    let total = match rows.first() {
      Some(row) => u64::try_from(row.total).map_err(|_| DomainError::InvalidTotalNumber)?,
      None => {
        let mut query =
          QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM contributors WHERE TRUE");

        apply_filters(&mut query, &filters);

        let count = query.build_query_scalar::<i64>().fetch_one(&self.0).await?;

        u64::try_from(count).map_err(|_| DomainError::InvalidTotalNumber)?
      }
    };

    let contributors = rows
      .into_iter()
      .map(|row| row.contributor.try_into())
      .collect::<DomainResult<Vec<Contributor>>>()?;

    Ok(PaginatedResult {
      items: contributors,
      total,
      page: pagination.page,
      per_page: pagination.per_page,
    })
  }

  async fn set_status(
    &self,
    id: ContributorId,
    status: ContributorStatus,
  ) -> DatabaseResult<Contributor> {
    let (status, suspended_until, status_reason) = match status {
      ContributorStatus::Active => (ContributorStatusRow::Active, None, None),
      ContributorStatus::Blocked { reason } => (ContributorStatusRow::Blocked, None, reason),
      ContributorStatus::Suspended { until, reason } => {
        (ContributorStatusRow::Suspended, Some(until), reason)
      }
    };

    let Some(row) = query_as::<_, ContributorRow>(
      r#"
      UPDATE contributors
        SET status = $1,
          suspended_until = $2,
          status_reason = $3
      WHERE id = $4
      RETURNING id, public_key, status, suspended_until, status_reason, reputation,
        attestation_status, attested_at, created_at, last_seen_at
      "#,
    )
    .bind(status)
    .bind(suspended_until)
    .bind(status_reason)
    .bind(id.0)
    .fetch_optional(&self.0)
    .await?
    else {
      return Err(DatabaseError::ContributorNotFound);
    };

    Ok(row.try_into()?)
  }

  async fn update_attestation(
    &self,
    id: ContributorId,
    status: AttestationStatus,
  ) -> DatabaseResult<Contributor> {
    let (attestation_status, attested_at) = match status {
      AttestationStatus::Unverified => (AttestationStatusRow::Unverified, None),
      AttestationStatus::Verified { attested_at } => {
        (AttestationStatusRow::Verified, Some(attested_at))
      }
    };

    let Some(row) = query_as::<_, ContributorRow>(
      r#"
      UPDATE contributors
        SET attestation_status = $1,
          attested_at = $2
      WHERE id = $3
      RETURNING id, public_key, status, suspended_until, status_reason, reputation,
        attestation_status, attested_at, created_at, last_seen_at
      "#,
    )
    .bind(attestation_status)
    .bind(attested_at)
    .bind(id.0)
    .fetch_optional(&self.0)
    .await?
    else {
      return Err(DatabaseError::ContributorNotFound);
    };

    Ok(row.try_into()?)
  }

  async fn update_last_seen(
    &self,
    id: ContributorId,
    last_seen_at: DateTime<Utc>,
  ) -> DatabaseResult<()> {
    let result = query(
      r#"
      UPDATE contributors
        SET last_seen_at = $1
      WHERE id = $2
      "#,
    )
    .bind(last_seen_at)
    .bind(id.0)
    .execute(&self.0)
    .await?;

    if result.rows_affected() == 0 {
      return Err(DatabaseError::ContributorNotFound);
    }

    Ok(())
  }

  async fn create(&self, contributor: NewContributor) -> DatabaseResult<Contributor> {
    let (attestation_status, attested_at) = match contributor.attestation_status {
      AttestationStatus::Unverified => (AttestationStatusRow::Unverified, None),
      AttestationStatus::Verified { attested_at } => {
        (AttestationStatusRow::Verified, Some(attested_at))
      }
    };

    let row = query_as::<_, ContributorRow>(
      r#"
      INSERT INTO contributors (
        id, public_key, status, reputation, 
        attestation_status, attested_at, created_at, last_seen_at
      ) VALUES (
        $1, $2, $3, $4,
        $5, $6, $7, $8
      )
      RETURNING id, public_key, status, suspended_until, status_reason, reputation,
        attestation_status, attested_at, created_at, last_seen_at
      "#,
    )
    .bind(contributor.id.0)
    .bind(contributor.public_key.0)
    .bind(ContributorStatusRow::Active)
    .bind(i32::from(contributor.reputation.get()))
    .bind(attestation_status)
    .bind(attested_at)
    .bind(contributor.created_at)
    .bind(contributor.created_at)
    .fetch_one(&self.0)
    .await?;

    Ok(row.try_into()?)
  }
  async fn find_contributor_for_update(
    &self,
    tx: &mut Transaction<'_, Postgres>,
    id: ContributorId,
  ) -> DatabaseResult<Option<Contributor>> {
    let row = query_as::<_, ContributorRow>(
      r#"
      SELECT id, public_key, status, suspended_until, status_reason, reputation,
        attestation_status, attested_at, created_at, last_seen_at
      FROM contributors
      WHERE id = $1
      FOR NO KEY UPDATE
      "#,
    )
    .bind(id.0)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.map(TryInto::try_into).transpose()?)
  }
}
