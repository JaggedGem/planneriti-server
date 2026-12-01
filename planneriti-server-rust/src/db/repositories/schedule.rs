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
      OverrideId, PeriodId,
      period::{DateOverride, SchedulePeriod},
    },
  },
};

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

    let mut overrides: Vec<DateOverride> = Vec::new();
    for override_row in rows {
      let rows: Vec<DateOverridePeriodsRow> = sqlx::query_as(
        r#"
      SELECT period_index, start_time, end_time
      FROM date_override_periods
      WHERE override_id = $1
      ORDER BY period_index ASC
      "#,
      )
      .bind(override_row.id)
      .fetch_all(&self.0)
      .await?;

      let periods = rows
        .into_iter()
        .map(|row| {
          let period_index =
            u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?;
          SchedulePeriod::new(period_index, row.start_time, row.end_time)
        })
        .collect::<Result<Vec<SchedulePeriod>, DomainError>>()?;

      let rows: Vec<DateOverrideRemovedPeriodsRow> = sqlx::query_as(
        r#"
      SELECT id, override_id, period_index, created_at
      FROM date_override_removed_periods
      WHERE override_id = $1
      ORDER BY period_index ASC
      "#,
      )
      .bind(override_row.id)
      .fetch_all(&self.0)
      .await?;

      let removals = rows
        .into_iter()
        .map(|row| -> Result<PeriodId, DomainError> {
          Ok(PeriodId::new(
            u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?,
          ))
        })
        .collect::<Result<Vec<PeriodId>, DomainError>>()?;

      overrides.push(DateOverride {
        id: OverrideId::new(override_row.id),
        date: override_row.date,
        mode: override_row.mode.try_into()?,
        reason: override_row.reason,
        is_active: override_row.is_active,
        source: override_row.source.try_into()?,
        periods,
        removals,
      });
    }

    Ok(overrides)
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

    let rows: Vec<DateOverridePeriodsRow> = sqlx::query_as(
      r#"
      SELECT period_index, start_time, end_time
      FROM date_override_periods
      WHERE override_id = $1
      ORDER BY period_index ASC
      "#,
    )
    .bind(row.id)
    .fetch_all(&self.0)
    .await?;

    let periods = rows
      .into_iter()
      .map(|row| {
        let period_index =
          u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?;
        SchedulePeriod::new(period_index, row.start_time, row.end_time)
      })
      .collect::<Result<Vec<SchedulePeriod>, DomainError>>()?;

    let rows: Vec<DateOverrideRemovedPeriodsRow> = sqlx::query_as(
      r#"
      SELECT id, override_id, period_index, created_at
      FROM date_override_removed_periods
      WHERE override_id = $1
      ORDER BY period_index ASC
      "#,
    )
    .bind(row.id)
    .fetch_all(&self.0)
    .await?;

    let removals = rows
      .into_iter()
      .map(|row| -> Result<PeriodId, DomainError> {
        Ok(PeriodId::new(
          u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?,
        ))
      })
      .collect::<Result<Vec<PeriodId>, DomainError>>()?;

    let r#override = DateOverride::new(
      row.id,
      date,
      row.mode,
      row.reason,
      row.is_active,
      row.source,
    )?
    .with_periods(periods, removals);

    Ok(Some(r#override))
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

    let mut overrides: Vec<DateOverride> = Vec::new();
    for override_row in rows {
      let rows: Vec<DateOverridePeriodsRow> = sqlx::query_as(
        r#"
      SELECT period_index, start_time, end_time
      FROM date_override_periods
      WHERE override_id = $1
      ORDER BY period_index ASC
      "#,
      )
      .bind(override_row.id)
      .fetch_all(&self.0)
      .await?;

      let periods = rows
        .into_iter()
        .map(|row| {
          let period_index =
            u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?;
          SchedulePeriod::new(period_index, row.start_time, row.end_time)
        })
        .collect::<Result<Vec<SchedulePeriod>, DomainError>>()?;

      let rows: Vec<DateOverrideRemovedPeriodsRow> = sqlx::query_as(
        r#"
      SELECT id, override_id, period_index, created_at
      FROM date_override_removed_periods
      WHERE override_id = $1
      ORDER BY period_index ASC
      "#,
      )
      .bind(override_row.id)
      .fetch_all(&self.0)
      .await?;

      let removals = rows
        .into_iter()
        .map(|row| -> Result<PeriodId, DomainError> {
          Ok(PeriodId::new(
            u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?,
          ))
        })
        .collect::<Result<Vec<PeriodId>, DomainError>>()?;

      overrides.push(DateOverride {
        id: OverrideId::new(override_row.id),
        date: override_row.date,
        mode: override_row.mode.try_into()?,
        reason: override_row.reason,
        is_active: override_row.is_active,
        source: override_row.source.try_into()?,
        periods,
        removals,
      });
    }

    Ok(overrides)
  }
}
