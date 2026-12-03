use chrono::NaiveDate;
use serde::Deserialize;

use crate::domain::schedule::{
  PeriodId,
  period::{OverrideMode, OverrideSource, SchedulePeriod},
};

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

impl Default for Pagination {
  fn default() -> Self {
    Self {
      page: Self::DEFAULT_PAGE,
      per_page: Self::DEFAULT_PER_PAGE,
    }
  }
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

#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct DateOverrideSorting {
  pub field: DateOverrideSortField,
  pub direction: SortDirection,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateOverrideSortField {
  #[default]
  Date,
  CreatedAt,
  UpdatedAt,
  Reason,
  IsActive,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortDirection {
  Asc,
  #[default]
  Desc,
}
