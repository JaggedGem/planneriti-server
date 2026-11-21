use chrono::NaiveDate;
use sqlx::{Pool, Postgres, QueryBuilder, Sqlite};

use crate::db::{
  Database, DatabaseResult,
  models::schedule::{DateOverridePeriodsRow, DateOverrideRemovedPeriodsRow, DateOverrideRow},
};

pub trait DateOverrideRepository {
  fn list_date_overrides(
    &self,
  ) -> impl Future<Output = DatabaseResult<Vec<DateOverrideRow>>> + Send;

  fn list_period_overrides_by_date_override_id(
    &self,
    override_id: i64,
  ) -> impl Future<Output = DatabaseResult<Vec<DateOverridePeriodsRow>>> + Send;

  fn list_period_removals_by_date_override_id(
    &self,
    override_id: i64,
  ) -> impl Future<Output = DatabaseResult<Vec<DateOverrideRemovedPeriodsRow>>> + Send;

  fn find_date_override(
    &self,
    date: NaiveDate,
    group_id: Option<&str>,
  ) -> impl Future<Output = DatabaseResult<Option<DateOverrideRow>>> + Send;

  fn list_date_overrides_for_period_paged(
    &self,
    start_date: Option<NaiveDate>,
    end_date: Option<NaiveDate>,
  ) -> impl Future<Output = DatabaseResult<Vec<DateOverrideRow>>> + Send;
}

macro_rules! impl_date_override_repository {
  ($database:ty) => {
    impl DateOverrideRepository for Pool<$database> {
      async fn list_date_overrides(&self) -> DatabaseResult<Vec<DateOverrideRow>> {
        Ok(
          sqlx::query_as(
            r#"
          SELECT id, date, mode, reason, replace_weekday, recover_from_date,
                 group_id, group_name, is_active, source, updated_by,
                 created_at, updated_at
          FROM date_overrides
          ORDER BY date ASC, group_id ASC
          "#,
          )
          .fetch_all(self)
          .await?,
        )
      }

      async fn list_period_overrides_by_date_override_id(
        &self,
        override_id: i64,
      ) -> DatabaseResult<Vec<DateOverridePeriodsRow>> {
        Ok(
          sqlx::query_as(
            r#"
          SELECT period_index, start_time, end_time
          FROM date_override_periods
          WHERE override_id = $1
          ORDER BY period_index ASC
          "#,
          )
          .bind(override_id)
          .fetch_all(self)
          .await?,
        )
      }

      async fn list_period_removals_by_date_override_id(
        &self,
        override_id: i64,
      ) -> DatabaseResult<Vec<DateOverrideRemovedPeriodsRow>> {
        Ok(
          sqlx::query_as(
            r#"
          SELECT id, override_id, period_index, created_at
          FROM date_override_removed_periods
          WHERE override_id = $1
          ORDER BY period_index ASC
          "#,
          )
          .bind(override_id)
          .fetch_all(self)
          .await?,
        )
      }

      async fn find_date_override(
        &self,
        date: NaiveDate,
        group_id: Option<&str>,
      ) -> DatabaseResult<Option<DateOverrideRow>> {
        let group_id = group_id.map(str::trim).filter(|value| !value.is_empty());
        let mut query = QueryBuilder::<$database>::new(
          r#"
          SELECT id, date, mode, reason, replace_weekday, recover_from_date,
                 group_id, group_name, is_active, source, updated_by,
                 created_at, updated_at
          FROM date_overrides
          WHERE date =
          "#,
        );
        query.push_bind(date).push(" AND is_active = TRUE AND ");

        match group_id {
          Some(requested_group_id) => {
            query
              .push("(group_id = ")
              .push_bind(requested_group_id)
              .push(" OR group_id = '' OR group_id IS NULL)");
          }
          None => {
            query.push("(group_id = '' OR group_id IS NULL)");
          }
        };

        query.push(" ORDER BY ");
        if group_id.is_some() {
          query.push("CASE WHEN group_id IS NULL OR group_id = '' THEN 1 ELSE 0 END, ");
        }
        query.push("id DESC LIMIT 1");

        Ok(
          query
            .build_query_as::<DateOverrideRow>()
            .fetch_optional(self)
            .await?,
        )
      }

      async fn list_date_overrides_for_period_paged(
        &self,
        start_date: Option<NaiveDate>,
        end_date: Option<NaiveDate>,
      ) -> DatabaseResult<Vec<DateOverrideRow>> {
        let mut query = QueryBuilder::<$database>::new(
          r#"
          SELECT id, date, mode, reason, replace_weekday, recover_from_date,
                 group_id, group_name, is_active, source, updated_by,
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

        query.push(" ORDER BY date ASC, group_id ASC");

        Ok(
          query
            .build_query_as::<DateOverrideRow>()
            .fetch_all(self)
            .await?,
        )
      }
    }
  };
}

impl_date_override_repository!(Postgres);
impl_date_override_repository!(Sqlite);

impl DateOverrideRepository for Database {
  async fn list_date_overrides(&self) -> DatabaseResult<Vec<DateOverrideRow>> {
    match self {
      Self::Postgres(pool) => pool.list_date_overrides().await,
      Self::SQLite(pool) => pool.list_date_overrides().await,
    }
  }

  async fn list_period_overrides_by_date_override_id(
    &self,
    override_id: i64,
  ) -> DatabaseResult<Vec<DateOverridePeriodsRow>> {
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
  ) -> DatabaseResult<Vec<DateOverrideRemovedPeriodsRow>> {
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

  async fn find_date_override(
    &self,
    date: NaiveDate,
    group_id: Option<&str>,
  ) -> DatabaseResult<Option<DateOverrideRow>> {
    match self {
      Self::Postgres(pool) => pool.find_date_override(date, group_id).await,
      Self::SQLite(pool) => pool.find_date_override(date, group_id).await,
    }
  }

  async fn list_date_overrides_for_period_paged(
    &self,
    start_date: Option<NaiveDate>,
    end_date: Option<NaiveDate>,
  ) -> DatabaseResult<Vec<DateOverrideRow>> {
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
