use chrono::{NaiveDate, NaiveDateTime};

#[derive(Debug, sqlx::FromRow)]
pub struct DateOverrideRow {
  pub id: u64,
  pub date: NaiveDate,
  pub mode: String,
  pub reason: String,

  // todo: change to a more robust data type
  pub replace_weekday: String,
  // end-todo
  pub recover_from_date: Option<NaiveDate>,
  pub group_id: String,
  pub group_name: String,
  pub is_active: bool,
  pub source: String,
  pub updated_by: String,
  pub created_at: NaiveDateTime,
  pub updated_at: NaiveDateTime,
}

#[derive(Debug, sqlx::FromRow)]
pub struct DateOverridePeriodsRow {
  pub id: u64,
  pub override_id: u64,
  pub period_index: u16,

  // todo: change to a better data type
  pub start_time: String,
  pub end_time: String,
  // end-todo
  pub created_at: NaiveDateTime,
}

#[derive(Debug, sqlx::FromRow)]
pub struct DateOverrideRemovedPeriodsRow {
  pub id: u64,
  pub override_id: u64,
  pub period_index: u16,
  pub created_at: NaiveDateTime,
}
