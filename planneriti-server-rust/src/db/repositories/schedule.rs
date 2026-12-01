use std::collections::HashMap;

use chrono::{NaiveDate, Utc};
use sqlx::{Postgres, QueryBuilder};

use crate::{
  common::PaginatedResult,
  db::{
    Database, DatabaseResult,
    models::schedule::{
      DateOverrideFilters, DateOverridePeriodsRow, DateOverrideRemovedPeriodsRow, DateOverrideRow,
      DateOverrideSortField, DateOverrideSorting, NewDateOverride, Pagination, SortDirection,
      UpdateDateOverride,
      UpdateValue::{self, Update},
    },
  },
  domain::{
    error::DomainError,
    schedule::{
      OverrideId, PeriodId,
      period::{DateOverride, SchedulePeriod},
    },
  },
};

pub struct ActiveUpdate {
  pub id: OverrideId,
  pub is_active: bool,
}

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

  fn update(
    &self,
    id: OverrideId,
    update: UpdateDateOverride,
  ) -> impl Future<Output = DatabaseResult<Option<DateOverride>>>;

  fn delete(&self, id: OverrideId) -> impl Future<Output = DatabaseResult<bool>>;

  fn bulk_delete(&self, ids: &[OverrideId]) -> impl Future<Output = DatabaseResult<u64>>;

  fn bulk_update_active(
    &self,
    updates: &[ActiveUpdate],
  ) -> impl Future<Output = DatabaseResult<u64>>;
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

fn add_update<T>(
  query: &mut sqlx::query_builder::Separated<'_, sqlx::Postgres, &str>,
  column: &str,
  value: UpdateValue<T>,
) -> bool
where
  T: 'static + sqlx::Encode<'static, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send,
{
  if let Update(value) = value {
    query
      .push(format!(" {column} = "))
      .push_bind_unseparated(value);

    return true;
  }

  false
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

  async fn create(&self, override_: NewDateOverride) -> DatabaseResult<DateOverride> {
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
    } = override_;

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
    .bind(mode.to_string())
    .bind(reason.clone())
    .bind(replace_weekday)
    .bind(recover_from_date)
    .bind(is_active)
    .bind(source.to_string())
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

  async fn update(
    &self,
    id: OverrideId,
    update: UpdateDateOverride,
  ) -> DatabaseResult<Option<DateOverride>> {
    let now = Utc::now();

    let UpdateDateOverride {
      mode,
      reason,
      replace_weekday,
      recover_from_date,
      is_active,
      source,
      updated_by,
      periods,
      removals,
    } = update;

    let mut tx = self.0.begin().await?;

    let exists = sqlx::query_scalar::<_, i64>("SELECT id FROM date_overrides WHERE id = $1")
      .bind(id.0)
      .fetch_optional(&mut *tx)
      .await?;

    if exists.is_none() {
      tx.rollback().await?;
      return Ok(None);
    }

    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      UPDATE date_overrides
      SET
      "#,
    );

    let mut separated = query.separated(",");
    let mut has_updates = false;

    has_updates =
      has_updates || add_update(&mut separated, "mode", mode.map(|val| val.to_string()));
    has_updates = has_updates || add_update(&mut separated, "reason", reason);
    has_updates = has_updates || add_update(&mut separated, "replace_weekday", replace_weekday);
    has_updates = has_updates || add_update(&mut separated, "recover_from_date", recover_from_date);
    has_updates = has_updates || add_update(&mut separated, "is_active", is_active);
    has_updates =
      has_updates || add_update(&mut separated, "source", source.map(|val| val.to_string()));
    has_updates = has_updates || add_update(&mut separated, "updated_by", updated_by);
    has_updates = has_updates || add_update(&mut separated, "updated_at", Update(now));

    query.push(" WHERE id = ").push_bind(id.0);

    if has_updates {
      query.build().execute(&mut *tx).await?;
    }

    if let Update(periods) = periods {
      sqlx::query("DELETE FROM date_override_periods WHERE override_id = $1")
        .bind(id.0)
        .execute(&mut *tx)
        .await?;

      if !periods.is_empty() {
        let mut query = QueryBuilder::<Postgres>::new(
          r#"
          INSERT INTO date_override_periods (
            override_id, period_index, start_time, end_time
          )
          "#,
        );

        query.push_values(periods, |mut row, period| {
          row
            .push_bind(id.0)
            .push_bind(i32::from(period.id.0))
            .push_bind(period.start_time)
            .push_bind(period.end_time);
        });

        query.build().execute(&mut *tx).await?;
      }
    }

    if let Update(removals) = removals {
      sqlx::query("DELETE FROM date_override_removed_periods WHERE override_id = $1")
        .bind(id.0)
        .execute(&mut *tx)
        .await?;

      if !removals.is_empty() {
        let mut query = QueryBuilder::<Postgres>::new(
          r#"
          INSERT INTO date_override_removed_periods (
            override_id, period_index
          )
          "#,
        );

        query.push_values(removals, |mut row, period_id| {
          row.push_bind(id.0).push_bind(i32::from(period_id.0));
        });

        query.build().execute(&mut *tx).await?;
      }
    }

    tx.commit().await?;

    let row: Option<DateOverrideRow> = sqlx::query_as(
      r#"
      SELECT id, date, mode, reason, replace_weekday, recover_from_date,
             is_active, source, updated_by, created_at, updated_at,
             0::bigint AS total
      FROM date_overrides
      WHERE id = $1
      "#,
    )
    .bind(id.0)
    .fetch_optional(&self.0)
    .await?;

    let Some(row) = row else {
      return Ok(None);
    };

    let mut details = load_override_details(self, &[row.id]).await?;
    let row_details = details.remove(&row.id).unwrap_or_default();
    Ok(Some(build_date_override(row, row_details)?))
  }

  async fn delete(&self, id: OverrideId) -> DatabaseResult<bool> {
    let deleted = sqlx::query("DELETE FROM date_overrides WHERE id = $1")
      .bind(id.0)
      .execute(&self.0)
      .await?
      .rows_affected();

    Ok(deleted == 1)
  }

  async fn bulk_delete(&self, ids: &[OverrideId]) -> DatabaseResult<u64> {
    let ids: Vec<i64> = ids.iter().map(|id| id.0).collect();

    let result = sqlx::query("DELETE FROM date_overrides WHERE id = ANY($1)")
      .bind(&ids)
      .execute(&self.0)
      .await?;

    Ok(result.rows_affected())
  }

  async fn bulk_update_active(&self, updates: &[ActiveUpdate]) -> DatabaseResult<u64> {
    let mut query = QueryBuilder::<Postgres>::new(
      "
    UPDATE date_overrides AS d
      SET is_active = up.is_active
      FROM (",
    );

    query.push_values(updates, |mut row, update| {
      row.push_bind(update.id.0).push_bind(update.is_active);
    });

    query.push(
      "
    ) AS up(id, is_active)
    WHERE d.id = up.id
    ",
    );

    let result = query.build().execute(&self.0).await?;

    Ok(result.rows_affected())
  }
}
