use std::collections::HashMap;

use chrono::NaiveDate;
use sqlx::{Postgres, QueryBuilder};

use crate::{
  db::{
    Database, DatabaseResult,
    models::schedule::{DateOverridePeriodsRow, DateOverrideRemovedPeriodsRow, DateOverrideRow},
  },
  domain::{
    error::DomainError,
    schedule::{
      PeriodId,
      period::{DateOverride, SchedulePeriod},
    },
  },
};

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

pub trait DateOverrideRepository {
  fn list(&self) -> impl Future<Output = DatabaseResult<Vec<DateOverride>>> + Send;

  fn find_by_date(
    &self,
    date: NaiveDate,
  ) -> impl Future<Output = DatabaseResult<Option<DateOverride>>> + Send;

  fn list_by_period_paged(
    &self,
    start_date: Option<NaiveDate>,
    end_date: Option<NaiveDate>,
  ) -> impl Future<Output = DatabaseResult<Vec<DateOverride>>> + Send;
}

impl DateOverrideRepository for Database {
  async fn list(&self) -> DatabaseResult<Vec<DateOverride>> {
    let rows: Vec<DateOverrideRow> = sqlx::query_as(
      r#"
      SELECT id, date, mode, reason, replace_weekday, recover_from_date,
             is_active, source, updated_by,
             created_at, updated_at
      FROM date_overrides
      ORDER BY date ASC
      "#,
    )
    .fetch_all(&self.0)
    .await?;

    build_date_overrides(self, rows).await
  }

  async fn find_by_date(&self, date: NaiveDate) -> DatabaseResult<Option<DateOverride>> {
    let row: Option<DateOverrideRow> = sqlx::query_as(
      r#"
        SELECT id, date, mode, reason, replace_weekday, recover_from_date,
               is_active, source, updated_by, created_at, updated_at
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

  async fn list_by_period_paged(
    &self,
    start_date: Option<NaiveDate>,
    end_date: Option<NaiveDate>,
  ) -> DatabaseResult<Vec<DateOverride>> {
    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      SELECT id, date, mode, reason, replace_weekday, recover_from_date,
             is_active, source, updated_by,
             created_at, updated_at
      FROM date_overrides
      WHERE 1 = 1
      "#,
    );

    if let Some(start_date) = start_date {
      query.push(" AND date >= ").push_bind(start_date);
    }
    if let Some(end_date) = end_date {
      query.push(" AND date <= ").push_bind(end_date);
    }

    query.push(" ORDER BY date ASC");

    let rows = query
      .build_query_as::<DateOverrideRow>()
      .fetch_all(&self.0)
      .await?;

    build_date_overrides(self, rows).await
  }
}
