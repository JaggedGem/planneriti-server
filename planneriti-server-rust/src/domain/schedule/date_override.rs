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
  Unchanged,
}

impl<T> UpdateValue<T> {
  pub fn map<U>(self, f: impl FnOnce(T) -> U) -> UpdateValue<U> {
    match self {
      Self::Update(value) => UpdateValue::Update(f(value)),
      Self::Unchanged => UpdateValue::Unchanged,
    }
  }

  pub fn is_empty(&self) -> bool {
    matches!(self, Self::Unchanged)
  }
}

impl<T> From<Option<T>> for UpdateValue<T> {
  fn from(value: Option<T>) -> Self {
    value.map_or_else(|| Self::Unchanged, |val| Self::Update(val))
  }
}

#[derive(Debug)]
pub enum UpdateResult<T> {
  Updated(T),
  Unchanged(T),
  NotFound,
}

pub struct UpdateDateOverride {
  pub mode: UpdateValue<OverrideMode>,
  pub reason: UpdateValue<String>,
  pub replace_weekday: UpdateValue<Option<String>>,
  pub recover_from_date: UpdateValue<Option<NaiveDate>>,
  pub is_active: UpdateValue<bool>,
  pub source: UpdateValue<OverrideSource>,

  pub periods: UpdateValue<Vec<SchedulePeriod>>,
  pub removals: UpdateValue<Vec<PeriodId>>,
}

pub enum UpdatedDateOverrideField<'a> {
  Mode(&'a OverrideMode),
  Reason(&'a String),
  ReplaceWeekday(&'a Option<String>),
  RecoverFromDate(&'a Option<NaiveDate>),
  IsActive(&'a bool),
  Source(&'a OverrideSource),
  Periods(&'a Vec<SchedulePeriod>),
  Removals(&'a Vec<PeriodId>),
}

impl UpdateDateOverride {
  pub fn updated_fields(&self) -> impl Iterator<Item = UpdatedDateOverrideField<'_>> {
    [
      match &self.mode {
        UpdateValue::Update(value) => Some(UpdatedDateOverrideField::Mode(value)),
        UpdateValue::Unchanged => None,
      },
      match &self.reason {
        UpdateValue::Update(value) => Some(UpdatedDateOverrideField::Reason(value)),
        UpdateValue::Unchanged => None,
      },
      match &self.replace_weekday {
        UpdateValue::Update(value) => Some(UpdatedDateOverrideField::ReplaceWeekday(value)),
        UpdateValue::Unchanged => None,
      },
      match &self.recover_from_date {
        UpdateValue::Update(value) => Some(UpdatedDateOverrideField::RecoverFromDate(value)),
        UpdateValue::Unchanged => None,
      },
      match &self.is_active {
        UpdateValue::Update(value) => Some(UpdatedDateOverrideField::IsActive(value)),
        UpdateValue::Unchanged => None,
      },
      match &self.source {
        UpdateValue::Update(value) => Some(UpdatedDateOverrideField::Source(value)),
        UpdateValue::Unchanged => None,
      },
      match &self.periods {
        UpdateValue::Update(value) => Some(UpdatedDateOverrideField::Periods(value)),
        UpdateValue::Unchanged => None,
      },
      match &self.removals {
        UpdateValue::Update(value) => Some(UpdatedDateOverrideField::Removals(value)),
        UpdateValue::Unchanged => None,
      },
    ]
    .into_iter()
    .flatten()
  }

  pub fn is_empty(&self) -> bool {
    self.updated_fields().next().is_none()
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

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn pagination_applies_defaults_clamps_sizes_and_keeps_offsets_in_range() {
    for (page, per_page, expected) in [
      (None, None, (1, 20, 0)),
      (Some(0), Some(0), (1, 1, 0)),
      (Some(2), Some(15), (2, 15, 15)),
      (
        Some(u32::MAX),
        Some(u32::MAX),
        (u32::MAX, 100, 429_496_729_400),
      ),
    ] {
      let result = Pagination::new(page, per_page);
      assert_eq!((result.page, result.per_page, result.offset()), expected);
      assert_eq!(result.limit(), i64::from(expected.1));
    }
  }

  #[test]
  fn update_value_maps_only_provided_values() {
    let update = UpdateValue::from(Some(2));
    assert!(!update.is_empty());
    assert!(matches!(
      update.map(|value| value * 3),
      UpdateValue::Update(6)
    ));

    let unchanged = UpdateValue::from(None::<u32>);
    assert!(unchanged.is_empty());
    let mapped: UpdateValue<String> = unchanged.map(|_| panic!("no value to map"));
    assert!(mapped.is_empty());
  }

  #[test]
  fn updated_fields_lists_only_updated_field_variants_and_values() {
    let update = UpdateDateOverride {
      mode: UpdateValue::Update(OverrideMode::Replace),
      reason: UpdateValue::Unchanged,
      replace_weekday: UpdateValue::Update(Some("monday".into())),
      recover_from_date: UpdateValue::Unchanged,
      is_active: UpdateValue::Update(false),
      source: UpdateValue::Unchanged,
      periods: UpdateValue::Update(Vec::new()),
      removals: UpdateValue::Unchanged,
    };

    let mut fields = update.updated_fields();
    assert!(matches!(
      fields.next(),
      Some(UpdatedDateOverrideField::Mode(OverrideMode::Replace))
    ));
    assert!(matches!(
      fields.next(),
      Some(UpdatedDateOverrideField::ReplaceWeekday(value)) if value.as_deref() == Some("monday")
    ));
    assert!(matches!(
      fields.next(),
      Some(UpdatedDateOverrideField::IsActive(value)) if !*value
    ));
    assert!(matches!(
      fields.next(),
      Some(UpdatedDateOverrideField::Periods(value)) if value.is_empty()
    ));
    assert!(fields.next().is_none());
    assert!(!update.is_empty());
  }
}
