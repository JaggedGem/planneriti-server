use chrono::{DateTime, Utc};
use sqlx::QueryBuilder;

use crate::{
  db::{
    Database, DatabaseError, DatabaseResult,
    models::schedule::{SchedulePeriodRow, ScheduleSyncStateRow},
  },
  domain::{
    error::{DomainError, DomainResult},
    schedule::period::{SchedulePeriod, ScheduleSyncState},
  },
};

pub trait ScheduleRepository {
  fn get_default_schedule(
    &self,
  ) -> impl Future<Output = DatabaseResult<Vec<SchedulePeriod>>> + Send;

  fn get_sync_state(
    &self,
  ) -> impl Future<Output = DatabaseResult<Option<ScheduleSyncState>>> + Send;

  fn touch_sync_state(
    &self,
    last_checked_at: DateTime<Utc>,
  ) -> impl Future<Output = DatabaseResult<()>> + Send;

  fn update_default_schedule(
    &self,
    sync_state: &ScheduleSyncStateRow,
    periods: &[SchedulePeriod],
  ) -> impl Future<Output = DatabaseResult<()>> + Send;
}

impl ScheduleRepository for Database {
  async fn get_default_schedule(&self) -> DatabaseResult<Vec<SchedulePeriod>> {
    let rows: Vec<SchedulePeriodRow> = sqlx::query_as(
      "SELECT number, start_time, end_time FROM schedule_periods WHERE schedule_id = 1",
    )
    .fetch_all(&self.0)
    .await?;

    let periods: DomainResult<Vec<SchedulePeriod>> = rows
      .into_iter()
      .map(|row| {
        let id = u16::try_from(row.number).map_err(|_| DomainError::InvalidPeriodNumber)?;
        let period = SchedulePeriod::new(id, row.start_time, row.end_time)?;

        Ok(period)
      })
      .collect();

    Ok(periods?)
  }

  async fn get_sync_state(&self) -> DatabaseResult<Option<ScheduleSyncState>> {
    let state: Option<ScheduleSyncStateRow> = sqlx::query_as(
      "SELECT import_id, published_at, last_checked_at FROM default_schedule WHERE id = 1",
    )
    .fetch_optional(&self.0)
    .await?;

    Ok(state.map(|row| ScheduleSyncState {
      import_id: row.import_id,
      published_at: row.published_at,
      last_checked_at: row.last_checked_at,
    }))
  }

  async fn touch_sync_state(&self, last_checked_at: DateTime<Utc>) -> DatabaseResult<()> {
    sqlx::query("UPDATE default_schedule SET last_checked_at = $1 WHERE id = 1")
      .bind(last_checked_at)
      .execute(&self.0)
      .await?;
    Ok(())
  }

  async fn update_default_schedule(
    &self,
    sync_state: &ScheduleSyncStateRow,
    periods: &[SchedulePeriod],
  ) -> DatabaseResult<()> {
    if periods.is_empty() {
      return Err(DatabaseError::NoPeriods);
    }

    let mut tx = self.0.begin().await?;

    let result = sqlx::query(
      r#"
        INSERT INTO default_schedule (
            id,
            import_id,
            published_at,
            last_checked_at
        )
        VALUES (1, $1, $2, $3)
        ON CONFLICT (id)
        DO UPDATE SET
            import_id = excluded.import_id,
            published_at = excluded.published_at,
            last_checked_at = excluded.last_checked_at
        WHERE excluded.published_at > default_schedule.published_at
           OR excluded.published_at = default_schedule.published_at
              AND excluded.import_id <> default_schedule.import_id
      "#,
    )
    .bind(sync_state.import_id.to_owned())
    .bind(sync_state.published_at)
    .bind(sync_state.last_checked_at)
    .execute(&mut *tx)
    .await?;

    if result.rows_affected() == 0 {
      tx.rollback().await?;
      return Ok(());
    }

    sqlx::query("DELETE FROM schedule_periods WHERE schedule_id = 1")
      .execute(&mut *tx)
      .await?;

    let mut query_builder = QueryBuilder::<sqlx::Postgres>::new(
      r#"
        INSERT INTO schedule_periods (
            schedule_id,
            number,
            start_time,
            end_time
        )
      "#,
    );

    query_builder.push_values(periods, |mut row, period| {
      row
        .push_bind(1)
        .push_bind(i32::from(period.id.0))
        .push_bind(period.start_time)
        .push_bind(period.end_time);
    });

    query_builder.build().execute(&mut *tx).await?;

    tx.commit().await?;

    Ok(())
  }
}
