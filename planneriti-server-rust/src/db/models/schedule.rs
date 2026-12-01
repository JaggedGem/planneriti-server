use chrono::{DateTime, NaiveDate, NaiveTime, Utc};

use crate::domain::schedule::{
  PeriodId,
  period::{OverrideMode, OverrideSource, SchedulePeriod, ScheduleSyncState},
};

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

#[derive(Debug, Clone, Default)]
pub struct DateOverrideFilters {
  pub start_date: Option<NaiveDate>,
  pub end_date: Option<NaiveDate>,
  pub is_active: Option<bool>,
  pub search: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct Pagination {
  pub page: u32,
  pub per_page: u32,
}

impl Pagination {
  pub const DEFAULT_PAGE: u32 = 1;
  pub const DEFAULT_PER_PAGE: u32 = 20;
  pub const MAX_PER_PAGE: u32 = 100;

  pub fn new(page: Option<u32>, per_page: Option<u32>) -> Self {
    Self {
      page: page.unwrap_or(Self::DEFAULT_PAGE).max(1),
      per_page: per_page
        .unwrap_or(Self::DEFAULT_PER_PAGE)
        .clamp(1, Self::MAX_PER_PAGE),
    }
  }

  pub fn offset(self) -> i64 {
    (self.page as i64 - 1) * self.per_page as i64
  }

  pub fn limit(self) -> i64 {
    self.per_page as i64
  }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DateOverrideSorting {
  pub field: DateOverrideSortField,
  pub direction: SortDirection,
}

#[derive(Debug, Clone, Copy, Default)]
pub enum DateOverrideSortField {
  #[default]
  Date,
  CreatedAt,
  UpdatedAt,
  Reason,
  IsActive,
}

#[derive(Debug, Clone, Copy, Default)]
pub enum SortDirection {
  Asc,
  #[default]
  Desc,
}

pub struct NewDateOverride {
  pub date: NaiveDate,
  pub mode: OverrideMode,
  pub reason: String,
  pub replace_weekday: Option<String>,
  pub recover_from_date: Option<NaiveDate>,
  pub is_active: bool,
  pub source: OverrideSource,
  pub updated_by: Option<String>,

  pub periods: Vec<SchedulePeriod>,
  pub removals: Vec<PeriodId>,
}

pub enum UpdateValue<T> {
  Update(T),
  NoChange,
}

impl<T> UpdateValue<T> {
  pub fn map<U>(self, f: impl FnOnce(T) -> U) -> UpdateValue<U> {
    match self {
      Self::Update(value) => UpdateValue::Update(f(value)),
      Self::NoChange => UpdateValue::NoChange,
    }
  }
}

pub struct UpdateDateOverride {
  pub mode: UpdateValue<OverrideMode>,
  pub reason: UpdateValue<String>,
  pub replace_weekday: UpdateValue<String>,
  pub recover_from_date: UpdateValue<NaiveDate>,
  pub is_active: UpdateValue<bool>,
  pub source: UpdateValue<OverrideSource>,
  pub updated_by: UpdateValue<String>,

  pub periods: UpdateValue<Vec<SchedulePeriod>>,
  pub removals: UpdateValue<Vec<PeriodId>>,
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
