use chrono::{DateTime, NaiveTime, Utc};

use crate::{
  db::{
    Database, DatabaseError, DatabaseResult,
    models::schedule::{SchedulePeriodRow, ScheduleSyncStateRow},
  },
  domain::{
    error::DomainError,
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

  fn get_default_schedule_snapshot(
    &self,
  ) -> impl Future<Output = DatabaseResult<Option<(ScheduleSyncState, Vec<SchedulePeriod>)>>> + Send;

  fn touch_matching_sync_state(
    &self,
    state: &ScheduleSyncState,
    last_checked_at: DateTime<Utc>,
  ) -> impl Future<Output = DatabaseResult<bool>> + Send;

  fn touch_sync_state(
    &self,
    last_checked_at: DateTime<Utc>,
  ) -> impl Future<Output = DatabaseResult<()>> + Send;

  fn update_default_schedule(
    &self,
    sync_state: &ScheduleSyncStateRow,
    periods: &[SchedulePeriod],
  ) -> impl Future<Output = DatabaseResult<bool>> + Send;
}

impl ScheduleRepository for Database {
  async fn get_default_schedule(&self) -> DatabaseResult<Vec<SchedulePeriod>> {
    let rows: Vec<SchedulePeriodRow> = sqlx::query_as(
      "SELECT number, start_time, end_time FROM schedule_periods WHERE schedule_id = 1 ORDER BY number",
    )
    .fetch_all(&self.0)
    .await?;

    rows
      .into_iter()
      .map(|row| Ok(SchedulePeriod::try_from(row)?))
      .collect()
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

  async fn get_default_schedule_snapshot(
    &self,
  ) -> DatabaseResult<Option<(ScheduleSyncState, Vec<SchedulePeriod>)>> {
    #[derive(sqlx::FromRow)]
    struct SnapshotRow {
      #[sqlx(flatten)]
      state: ScheduleSyncStateRow,
      number: Option<i32>,
      start_time: Option<NaiveTime>,
      end_time: Option<NaiveTime>,
    }

    let rows = sqlx::query_as::<_, SnapshotRow>(
      "SELECT s.import_id, s.published_at, s.last_checked_at, p.number, p.start_time, p.end_time
       FROM default_schedule AS s
       LEFT JOIN schedule_periods AS p ON p.schedule_id = s.id
       WHERE s.id = 1 ORDER BY p.number",
    )
    .fetch_all(&self.0)
    .await?;
    let Some(first) = rows.first() else {
      return Ok(None);
    };
    let state = ScheduleSyncState {
      import_id: first.state.import_id.clone(),
      published_at: first.state.published_at,
      last_checked_at: first.state.last_checked_at,
    };
    let mut periods = Vec::with_capacity(rows.len());
    for row in rows {
      match (row.number, row.start_time, row.end_time) {
        (Some(number), Some(start_time), Some(end_time)) => {
          periods.push(SchedulePeriod::try_from(SchedulePeriodRow {
            number,
            start_time,
            end_time,
          })?);
        }
        (None, None, None) => {}
        _ => return Err(DomainError::InvalidTimeFormat.into()),
      }
    }

    Ok(Some((state, periods)))
  }

  async fn touch_matching_sync_state(
    &self,
    state: &ScheduleSyncState,
    last_checked_at: DateTime<Utc>,
  ) -> DatabaseResult<bool> {
    let result = sqlx::query(
      "UPDATE default_schedule SET last_checked_at = GREATEST(last_checked_at, $1)
       WHERE id = 1 AND import_id = $2 AND published_at = $3",
    )
    .bind(last_checked_at)
    .bind(&state.import_id)
    .bind(state.published_at)
    .execute(&self.0)
    .await?;
    Ok(result.rows_affected() > 0)
  }

  async fn touch_sync_state(&self, last_checked_at: DateTime<Utc>) -> DatabaseResult<()> {
    sqlx::query(
      "UPDATE default_schedule SET last_checked_at = GREATEST(last_checked_at, $1) WHERE id = 1",
    )
    .bind(last_checked_at)
    .execute(&self.0)
    .await?;
    Ok(())
  }

  async fn update_default_schedule(
    &self,
    sync_state: &ScheduleSyncStateRow,
    periods: &[SchedulePeriod],
  ) -> DatabaseResult<bool> {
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
              AND excluded.last_checked_at >= default_schedule.last_checked_at
      "#,
    )
    .bind(&sync_state.import_id)
    .bind(sync_state.published_at)
    .bind(sync_state.last_checked_at)
    .execute(&mut *tx)
    .await?;

    if result.rows_affected() == 0 {
      tx.rollback().await?;
      return Ok(false);
    }

    sqlx::query("DELETE FROM schedule_periods WHERE schedule_id = 1")
      .execute(&mut *tx)
      .await?;

    let mut numbers = Vec::with_capacity(periods.len());
    let mut starts = Vec::with_capacity(periods.len());
    let mut ends = Vec::with_capacity(periods.len());
    for period in periods {
      numbers.push(i32::from(period.id.0));
      starts.push(period.start_time);
      ends.push(period.end_time);
    }
    sqlx::query(
      "INSERT INTO schedule_periods (schedule_id, number, start_time, end_time)
       SELECT 1, number, start_time, end_time FROM UNNEST($1::INT[], $2::TIME[], $3::TIME[])
         AS periods(number, start_time, end_time)",
    )
    .bind(&numbers)
    .bind(&starts)
    .bind(&ends)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(true)
  }
}
