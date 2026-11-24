use chrono::{NaiveDate, NaiveTime, Weekday};

use super::{OverrideId, PeriodId};
use crate::common::serde::time::minute_precision;
use crate::domain::error::{DomainError, DomainResult};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct SchedulePeriod {
  pub id: PeriodId,

  #[serde(with = "minute_precision")]
  pub start_time: NaiveTime,

  #[serde(with = "minute_precision")]
  pub end_time: NaiveTime,
}

impl SchedulePeriod {
  pub fn new(id: u16, start_time: NaiveTime, end_time: NaiveTime) -> DomainResult<Self> {
    if start_time >= end_time {
      return Err(crate::domain::error::DomainError::InvalidStartEndTime);
    }

    Ok(Self {
      id: PeriodId::new(id),
      start_time,
      end_time,
    })
  }
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "lowercase")]
pub enum OverrideSource {
  Manual,
  Ocr,
  Import,
}

impl TryFrom<String> for OverrideSource {
  type Error = DomainError;

  fn try_from(value: String) -> DomainResult<Self> {
    if value == "import" {
      Ok(OverrideSource::Import)
    } else if value == "manual" {
      Ok(OverrideSource::Manual)
    } else if value == "ocr" {
      Ok(OverrideSource::Ocr)
    } else {
      Err(DomainError::InvalidOverrideSource)
    }
  }
}

pub struct DateOverride {
  pub id: OverrideId,
  pub date: NaiveDate,
  pub mode: OverrideMode,
  pub reason: String,
  pub is_active: bool,
  pub source: OverrideSource,
}

impl DateOverride {
  pub fn new(
    id: i64,
    date: NaiveDate,
    mode: String,
    reason: String,
    is_active: bool,
    source: String,
  ) -> DomainResult<Self> {
    Ok(Self {
      id: OverrideId::new(id),
      date,
      mode: mode.try_into()?,
      reason,
      is_active,
      source: source.try_into()?,
    })
  }
}

pub enum DayState {
  Empty,
  Partial,
  Normal,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "lowercase")]
pub enum OverrideMode {
  Replace,
  Modify,
  Empty,
}

impl TryFrom<String> for OverrideMode {
  type Error = DomainError;

  fn try_from(value: String) -> DomainResult<Self> {
    if value == "replace" {
      Ok(OverrideMode::Replace)
    } else if value == "modify" {
      Ok(OverrideMode::Modify)
    } else if value == "empty" {
      Ok(OverrideMode::Empty)
    } else {
      Err(DomainError::InvalidOverrideMode)
    }
  }
}

pub enum WeekType {
  Odd,
  Even,
}

pub enum RecoverySource {
  Date {
    date: NaiveDate,
  },
  Weekday {
    weekday: Weekday,
    week_type: Option<WeekType>,
  },
}

pub struct EffectiveScheduleDay {
  date: NaiveDate,
  periods: Vec<SchedulePeriod>,
}

impl EffectiveScheduleDay {
  pub fn date(&self) -> NaiveDate {
    self.date
  }

  pub fn periods(&self) -> &[SchedulePeriod] {
    &self.periods
  }
}

pub struct ScheduleOverride {
  pub id: OverrideId,
  pub mode: OverrideMode,
  pub reason: String,
  pub source: OverrideSource,
  pub recovery_source: Option<RecoverySource>,

  pub removed_periods: Vec<PeriodId>,
  pub overridden_periods: Vec<SchedulePeriod>,
}

impl ScheduleOverride {
  pub fn new(
    meta: DateOverride,
    recovery_source: Option<RecoverySource>,
    removed: Vec<PeriodId>,
    overridden: Vec<SchedulePeriod>,
  ) -> Self {
    Self {
      id: meta.id,
      mode: meta.mode,
      reason: meta.reason,
      source: meta.source,
      recovery_source,
      removed_periods: removed,
      overridden_periods: overridden,
    }
  }
}

pub struct EffectiveScheduleWeek {
  days: Vec<EffectiveScheduleDay>,
}

impl EffectiveScheduleWeek {
  pub fn days(&self) -> &[EffectiveScheduleDay] {
    &self.days
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn schedule_period_requires_positive_duration() {
    let start = NaiveTime::from_hms_opt(8, 0, 0).unwrap();
    let end = NaiveTime::from_hms_opt(9, 20, 0).unwrap();
    let period = SchedulePeriod::new(2, start, end).unwrap();

    assert_eq!(period.id.0, 2);
    assert_eq!(period.start_time, start);
    assert_eq!(period.end_time, end);
    assert!(SchedulePeriod::new(2, end, start).is_err());
    assert!(SchedulePeriod::new(2, start, start).is_err());
  }

  #[test]
  fn schedule_period_serializes_minute_precision() {
    let period = SchedulePeriod::new(
      0,
      NaiveTime::from_hms_opt(8, 5, 42).unwrap(),
      NaiveTime::from_hms_opt(9, 25, 59).unwrap(),
    )
    .unwrap();

    let json = serde_json::to_value(period).unwrap();
    assert_eq!(json["start_time"], "08:05");
    assert_eq!(json["end_time"], "09:25");
  }

  #[test]
  fn override_mode_and_source_accept_only_supported_values() {
    for (value, expected) in [
      ("replace", "replace"),
      ("modify", "modify"),
      ("empty", "empty"),
    ] {
      let mode = OverrideMode::try_from(value.to_owned()).unwrap();
      assert_eq!(
        serde_json::to_value(mode).unwrap(),
        serde_json::Value::String(expected.into())
      );
    }
    assert!(matches!(
      OverrideMode::try_from("unknown".to_owned()),
      Err(DomainError::InvalidOverrideMode)
    ));

    for (value, expected) in [("manual", "manual"), ("ocr", "ocr"), ("import", "import")] {
      let source = OverrideSource::try_from(value.to_owned()).unwrap();
      assert_eq!(
        serde_json::to_value(source).unwrap(),
        serde_json::Value::String(expected.into())
      );
    }
    assert!(matches!(
      OverrideSource::try_from("unknown".to_owned()),
      Err(DomainError::InvalidOverrideSource)
    ));
  }
}
