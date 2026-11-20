use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};

#[derive(Debug, sqlx::FromRow)]
pub struct DateOverrideRow {
  pub id: i32,
  pub date: NaiveDate,
  pub mode: String,
  pub reason: String,

  pub replace_weekday: Option<String>,
  pub recover_from_date: Option<NaiveDate>,
  pub group_id: Option<String>,
  pub group_name: Option<String>,
  pub is_active: Option<bool>,
  pub source: String,
  pub updated_by: Option<String>,
  pub created_at: NaiveDateTime,
  pub updated_at: NaiveDateTime,
}

#[derive(Debug, sqlx::FromRow)]
pub struct DateOverridePeriodsRow {
  // pub id: i64,
  // pub override_id: i64,
  pub period_index: i32,

  // todo: change to a better data type
  pub start_time: String,
  pub end_time: String,
  // end-todo
  // pub created_at: NaiveDateTime,
}

#[derive(Debug, sqlx::FromRow)]
pub struct DateOverrideRemovedPeriodsRow {
  pub id: i64,
  pub override_id: i64,
  pub period_index: i16,
  pub created_at: NaiveDateTime,
}

#[derive(Debug, sqlx::FromRow)]
pub struct SchedulePeriodRow {
  pub number: i16,
  pub start_time: NaiveTime,
  pub end_time: NaiveTime,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ScheduleSyncStateRow {
  pub import_id: String,
  pub published_at: DateTime<Utc>,
  pub last_checked_at: DateTime<Utc>,
}
