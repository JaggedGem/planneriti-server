use chrono::NaiveDate;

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
