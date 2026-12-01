use std::collections::HashMap;

use chrono::NaiveDate;
use sqlx::{Postgres, QueryBuilder};

use crate::{
  common::PaginatedResult,
  db::{
    Database, DatabaseResult,
    models::schedule::{
      DateOverrideFilters, DateOverridePeriodsRow, DateOverrideRemovedPeriodsRow, DateOverrideRow,
      DateOverrideSortField, DateOverrideSorting, NewDateOverride, Pagination, SortDirection,
    },
  },
  domain::{
    error::DomainError,
    schedule::{
      OverrideId, PeriodId,
      period::{DateOverride, OverrideMode, OverrideSource, SchedulePeriod},
    },
  },
};

pub trait DateOverrideRepository {
  fn list(
    &self,
    filters: &DateOverrideFilters,
    pagination: &Pagination,
    sorting: &DateOverrideSorting,
  ) -> impl Future<Output = DatabaseResult<PaginatedResult<DateOverride>>> + Send;

  fn find_by_date(
    &self,
    date: NaiveDate,
  ) -> impl Future<Output = DatabaseResult<Option<DateOverride>>> + Send;

  fn create(
    &self,
    override_: NewDateOverride,
  ) -> impl Future<Output = DatabaseResult<DateOverride>>;
}

#[derive(Default)]
struct OverrideDetails {
  periods: Vec<SchedulePeriod>,
  removals: Vec<PeriodId>,
}

async fn load_override_details(
  database: &Database,
  override_ids: &[i64],
) -> DatabaseResult<HashMap<i64, OverrideDetails>> {
  let mut details = HashMap::new();

  if override_ids.is_empty() {
    return Ok(details);
  }

  let period_rows: Vec<DateOverridePeriodsRow> = sqlx::query_as(
    r#"
    SELECT override_id, period_index, start_time, end_time
    FROM date_override_periods
    WHERE override_id = ANY($1)
    ORDER BY override_id ASC, period_index ASC
    "#,
  )
  .bind(override_ids.to_vec())
  .fetch_all(&database.0)
  .await?;

  for row in period_rows {
    let period_index =
      u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?;
    let period = SchedulePeriod::new(period_index, row.start_time, row.end_time)?;
    details
      .entry(row.override_id)
      .or_default()
      .periods
      .push(period);
  }

  let removal_rows: Vec<DateOverrideRemovedPeriodsRow> = sqlx::query_as(
    r#"
    SELECT override_id, period_index
    FROM date_override_removed_periods
    WHERE override_id = ANY($1)
    ORDER BY override_id ASC, period_index ASC
    "#,
  )
  .bind(override_ids.to_vec())
  .fetch_all(&database.0)
  .await?;

  for row in removal_rows {
    let period_index =
      u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?;
    details
      .entry(row.override_id)
      .or_default()
      .removals
      .push(PeriodId::new(period_index));
  }

  Ok(details)
}

fn build_date_override(
  row: DateOverrideRow,
  details: OverrideDetails,
) -> DatabaseResult<DateOverride> {
  Ok(
    DateOverride::new(
      row.id,
      row.date,
      row.mode,
      row.reason,
      row.is_active,
      row.source,
    )?
    .with_periods(details.periods, details.removals),
  )
}

async fn build_date_overrides(
  database: &Database,
  rows: Vec<DateOverrideRow>,
) -> DatabaseResult<Vec<DateOverride>> {
  let override_ids = rows.iter().map(|row| row.id).collect::<Vec<_>>();
  let mut details = load_override_details(database, &override_ids).await?;

  rows
    .into_iter()
    .map(|row| {
      let row_details = details.remove(&row.id).unwrap_or_default();
      build_date_override(row, row_details)
    })
    .collect()
}

fn apply_filters(query: &mut QueryBuilder<Postgres>, filters: &DateOverrideFilters) {
  if let Some(start_date) = filters.start_date {
    query.push(" AND date >= ").push_bind(start_date);
  }

  if let Some(end_date) = filters.end_date {
    query.push(" AND date <= ").push_bind(end_date);
  }

  if let Some(is_active) = filters.is_active {
    query.push(" AND is_active = ").push_bind(is_active);
  }

  if let Some(search) = filters.search.as_deref() {
    query
      .push(" AND reason ILIKE ")
      .push_bind(format!("%{search}%"));
  }
}

impl DateOverrideRepository for Database {
  async fn list(
    &self,
    filters: &DateOverrideFilters,
    pagination: &Pagination,
    sorting: &DateOverrideSorting,
  ) -> DatabaseResult<PaginatedResult<DateOverride>> {
    let mut query = QueryBuilder::<Postgres>::new(
      r#"
        SELECT id, date, mode, reason, replace_weekday, recover_from_date,
               is_active, source, updated_by, created_at, updated_at,
               COUNT(*) OVER() AS total
        FROM date_overrides
        WHERE TRUE
        "#,
    );

    apply_filters(&mut query, filters);

    let sort_field = match sorting.field {
      DateOverrideSortField::CreatedAt => "created_at",
      DateOverrideSortField::IsActive => "is_active",
      DateOverrideSortField::Reason => "reason",
      DateOverrideSortField::UpdatedAt => "updated_at",
      DateOverrideSortField::Date => "date",
    };

    let sort_direction = match sorting.direction {
      SortDirection::Asc => "ASC",
      SortDirection::Desc => "DESC",
    };

    query.push(format!(" ORDER BY {sort_field} {sort_direction}, id ASC"));

    query
      .push(" OFFSET ")
      .push_bind(pagination.offset())
      .push(" LIMIT ")
      .push_bind(pagination.limit());

    let rows = query
      .build_query_as::<DateOverrideRow>()
      .fetch_all(&self.0)
      .await?;

    let total = match rows.first() {
      Some(row) => u64::try_from(row.total).map_err(|_| DomainError::InvalidTotalNumber)?,
      None => {
        let mut query =
          QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM date_overrides WHERE TRUE");

        apply_filters(&mut query, filters);

        let count = query.build_query_scalar::<i64>().fetch_one(&self.0).await?;

        u64::try_from(count).map_err(|_| DomainError::InvalidTotalNumber)?
      }
    };

    let overrides = build_date_overrides(self, rows).await?;

    Ok(PaginatedResult {
      total,
      items: overrides,
      page: pagination.page,
      per_page: pagination.per_page,
    })
  }

  async fn find_by_date(&self, date: NaiveDate) -> DatabaseResult<Option<DateOverride>> {
    let row: Option<DateOverrideRow> = sqlx::query_as(
      r#"
        SELECT id, date, mode, reason, replace_weekday, recover_from_date,
               is_active, source, updated_by, created_at, updated_at,
               0::bigint AS total
        FROM date_overrides
        WHERE date = $1 AND is_active = TRUE
        LIMIT 1
        "#,
    )
    .bind(date)
    .fetch_optional(&self.0)
    .await?;

    let Some(row) = row else {
      return Ok(None);
    };

    let mut details = load_override_details(self, &[row.id]).await?;
    let row_details = details.remove(&row.id).unwrap_or_default();
    Ok(Some(build_date_override(row, row_details)?))
  }

  async fn create(&self, r#override: NewDateOverride) -> DatabaseResult<DateOverride> {
    let NewDateOverride {
      date,
      mode,
      reason,
      replace_weekday,
      recover_from_date,
      is_active,
      source,
      updated_by,
      periods,
      removals,
    } = r#override;

    let mut tx = self.0.begin().await?;

    let id = sqlx::query_scalar::<_, i64>(
      r#"
      INSERT INTO date_overrides (
        date, mode, reason, replace_weekday, recover_from_date,
        is_active, source, updated_by
      ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
       RETURNING id
      "#,
    )
    .bind(date)
    .bind(match mode {
      OverrideMode::Empty => "empty",
      OverrideMode::Modify => "modify",
      OverrideMode::Replace => "replace",
    })
    .bind(reason.clone())
    .bind(replace_weekday)
    .bind(recover_from_date)
    .bind(is_active)
    .bind(match source {
      OverrideSource::Import => "import",
      OverrideSource::Manual => "manual",
      OverrideSource::Ocr => "ocr",
    })
    .bind(updated_by)
    .fetch_one(&mut *tx)
    .await?;

    if !periods.is_empty() {
      let mut query = QueryBuilder::<Postgres>::new(
        r#"
      INSERT INTO date_override_periods (
        override_id, period_index, start_time, end_time
      )
      "#,
      );

      query.push_values(periods.clone(), |mut row, period| {
        row
          .push_bind(id)
          .push_bind(i32::from(period.id.0))
          .push_bind(period.start_time)
          .push_bind(period.end_time);
      });

      query.build().execute(&mut *tx).await?;
    }

    if !removals.is_empty() {
      let mut query = QueryBuilder::<Postgres>::new(
        r#"
      INSERT INTO date_override_removed_periods (
        override_id, period_index
      )
      "#,
      );

      query.push_values(removals.clone(), |mut row, period_id| {
        row.push_bind(id).push_bind(i32::from(period_id.0));
      });

      query.build().execute(&mut *tx).await?;
    }

    tx.commit().await?;

    Ok(DateOverride {
      id: OverrideId::new(id),
      date,
      mode,
      reason,
      is_active,
      source,
      periods,
      removals,
    })
  }
}
