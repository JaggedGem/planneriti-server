use chrono::NaiveDate;
use sqlx::{Pool, Postgres, QueryBuilder, Sqlite};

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
  fn list_date_overrides(&self) -> impl Future<Output = DatabaseResult<Vec<DateOverride>>> + Send;

  fn list_period_overrides_by_date_override_id(
    &self,
    override_id: i64,
  ) -> impl Future<Output = DatabaseResult<Vec<SchedulePeriod>>> + Send;

  fn list_period_removals_by_date_override_id(
    &self,
    override_id: i64,
  ) -> impl Future<Output = DatabaseResult<Vec<PeriodId>>> + Send;

  fn find_date_override(
    &self,
    date: NaiveDate,
  ) -> impl Future<Output = DatabaseResult<Option<DateOverride>>> + Send;

  //todo: change this to a domain type
  fn list_date_overrides_for_period_paged(
    &self,
    start_date: Option<NaiveDate>,
    end_date: Option<NaiveDate>,
  ) -> impl Future<Output = DatabaseResult<Vec<DateOverride>>> + Send;
}

macro_rules! impl_date_override_repository {
  ($database:ty) => {
    impl DateOverrideRepository for Pool<$database> {
      async fn list_period_overrides_by_date_override_id(
        &self,
        override_id: i64,
      ) -> DatabaseResult<Vec<SchedulePeriod>> {
        let rows: Vec<DateOverridePeriodsRow> = sqlx::query_as(
          r#"
          SELECT period_index, start_time, end_time
          FROM date_override_periods
          WHERE override_id = $1
          ORDER BY period_index ASC
          "#,
        )
        .bind(override_id)
        .fetch_all(self)
        .await?;

        rows
          .into_iter()
          .map(|row| {
            let period_index =
              u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?;
            Ok(SchedulePeriod::new(
              period_index,
              row.start_time,
              row.end_time,
            )?)
          })
          .collect()
      }

      async fn list_date_overrides(&self) -> DatabaseResult<Vec<DateOverride>> {
        let rows: Vec<DateOverrideRow> = sqlx::query_as(
          r#"
          SELECT id, date, mode, reason, replace_weekday, recover_from_date,
                 is_active, source, updated_by,
                 created_at, updated_at
          FROM date_overrides
          ORDER BY date ASC
          "#,
        )
        .fetch_all(self)
        .await?;

        rows
          .into_iter()
          .map(|row| {
            Ok(DateOverride {
              id: OverrideId::new(row.id),
              date: row.date,
              mode: row.mode.try_into()?,
              reason: row.reason,
              is_active: row.is_active,
              source: row.source.try_into()?,
            })
          })
          .collect()
      }

      async fn list_period_removals_by_date_override_id(
        &self,
        override_id: i64,
      ) -> DatabaseResult<Vec<PeriodId>> {
        let rows: Vec<DateOverrideRemovedPeriodsRow> = sqlx::query_as(
          r#"
          SELECT id, override_id, period_index, created_at
          FROM date_override_removed_periods
          WHERE override_id = $1
          ORDER BY period_index ASC
          "#,
        )
        .bind(override_id)
        .fetch_all(self)
        .await?;

        rows
          .into_iter()
          .map(|row| {
            Ok(PeriodId::new(
              u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?,
            ))
          })
          .collect()
      }

      async fn find_date_override(&self, date: NaiveDate) -> DatabaseResult<Option<DateOverride>> {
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
        .fetch_optional(self)
        .await?;

        row
          .map(|row| {
            Ok(DateOverride::new(
              row.id,
              row.date,
              row.mode,
              row.reason,
              row.is_active,
              row.source,
            )?)
          })
          .transpose()
      }

      async fn list_date_overrides_for_period_paged(
        &self,
        start_date: Option<NaiveDate>,
        end_date: Option<NaiveDate>,
      ) -> DatabaseResult<Vec<DateOverride>> {
        let mut query = QueryBuilder::<$database>::new(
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
          .fetch_all(self)
          .await?;

        rows
          .into_iter()
          .map(|row| {
            Ok(DateOverride::new(
              row.id,
              row.date,
              row.mode,
              row.reason,
              row.is_active,
              row.source,
            )?)
          })
          .collect()
      }
    }
  };
}

impl_date_override_repository!(Postgres);
impl_date_override_repository!(Sqlite);

impl DateOverrideRepository for Database {
  async fn list_date_overrides(&self) -> DatabaseResult<Vec<DateOverride>> {
    match self {
      Self::Postgres(pool) => pool.list_date_overrides().await,
      Self::SQLite(pool) => pool.list_date_overrides().await,
    }
  }

  async fn list_period_overrides_by_date_override_id(
    &self,
    override_id: i64,
  ) -> DatabaseResult<Vec<SchedulePeriod>> {
    match self {
      Self::Postgres(pool) => {
        pool
          .list_period_overrides_by_date_override_id(override_id)
          .await
      }
      Self::SQLite(pool) => {
        pool
          .list_period_overrides_by_date_override_id(override_id)
          .await
      }
    }
  }

  async fn list_period_removals_by_date_override_id(
    &self,
    override_id: i64,
  ) -> DatabaseResult<Vec<PeriodId>> {
    match self {
      Self::Postgres(pool) => {
        pool
          .list_period_removals_by_date_override_id(override_id)
          .await
      }
      Self::SQLite(pool) => {
        pool
          .list_period_removals_by_date_override_id(override_id)
          .await
      }
    }
  }

  async fn find_date_override(&self, date: NaiveDate) -> DatabaseResult<Option<DateOverride>> {
    match self {
      Self::Postgres(pool) => pool.find_date_override(date).await,
      Self::SQLite(pool) => pool.find_date_override(date).await,
    }
  }

  async fn list_date_overrides_for_period_paged(
    &self,
    start_date: Option<NaiveDate>,
    end_date: Option<NaiveDate>,
  ) -> DatabaseResult<Vec<DateOverride>> {
    match self {
      Self::Postgres(pool) => {
        pool
          .list_date_overrides_for_period_paged(start_date, end_date)
          .await
      }
      Self::SQLite(pool) => {
        pool
          .list_date_overrides_for_period_paged(start_date, end_date)
          .await
      }
    }
  }
}
