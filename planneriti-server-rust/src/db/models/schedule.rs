use chrono::{DateTime, NaiveDate, NaiveTime, Utc};

pub use crate::domain::schedule::date_override::{
  NewDateOverride, UpdateDateOverride, UpdateValue,
};

use crate::domain::schedule::period::ScheduleSyncState;

#[derive(Debug, sqlx::FromRow)]
pub struct DateOverrideRow {
  pub id: i64,
  pub date: NaiveDate,
  pub mode: String,
  pub reason: String,

  pub replace_weekday: Option<String>,
  pub recover_from_date: Option<NaiveDate>,
  pub is_active: bool,
  pub source: String,
  pub updated_by: Option<String>,
  pub created_at: DateTime<Utc>,
  pub updated_at: DateTime<Utc>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct DateOverrideListRow {
  #[sqlx(flatten)]
  pub date_override: DateOverrideRow,
  pub total: i64,
}

#[derive(Debug, sqlx::FromRow)]
pub struct DateOverridePeriodsRow {
  pub override_id: i64,
  pub period_index: i32,
  pub start_time: NaiveTime,
  pub end_time: NaiveTime,
}

#[derive(Debug, sqlx::FromRow)]
pub struct DateOverrideRemovedPeriodsRow {
  pub override_id: i64,
  pub period_index: i32,
}

#[derive(Debug, sqlx::FromRow)]
pub struct SchedulePeriodRow {
  pub number: i32,
  pub start_time: NaiveTime,
  pub end_time: NaiveTime,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ScheduleSyncStateRow {
  pub import_id: String,
  pub published_at: DateTime<Utc>,
  pub last_checked_at: DateTime<Utc>,
}

impl From<&ScheduleSyncState> for ScheduleSyncStateRow {
  fn from(value: &ScheduleSyncState) -> Self {
    Self {
      import_id: value.import_id.clone(),
      published_at: value.published_at,
      last_checked_at: value.last_checked_at,
    }
  }
}

#[cfg(test)]
mod tests {
  use chrono::{TimeZone, Utc};
  use pretty_assertions::assert_eq;

  use super::*;

  #[test]
  fn sync_state_row_conversion_preserves_every_field() {
    let state = ScheduleSyncState {
      import_id: "import-1".into(),
      published_at: Utc.with_ymd_and_hms(2026, 3, 18, 10, 0, 0).unwrap(),
      last_checked_at: Utc.with_ymd_and_hms(2026, 3, 18, 12, 30, 0).unwrap(),
    };

    let row = ScheduleSyncStateRow::from(&state);

    assert_eq!(row.import_id, "import-1");
    assert_eq!(row.published_at, state.published_at);
    assert_eq!(row.last_checked_at, state.last_checked_at);
  }
}
