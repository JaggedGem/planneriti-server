use chrono::{DateTime, NaiveDate, NaiveTime, Utc, Weekday};

use super::{OverrideId, PeriodId};
use crate::common::serde::time::minute_precision;
use crate::domain::error::{DomainError, DomainResult};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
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

#[derive(Debug, Serialize, Clone, Deserialize)]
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

impl std::fmt::Display for OverrideSource {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(match self {
      Self::Import => "import",
      Self::Manual => "manual",
      Self::Ocr => "ocr",
    })
  }
}

pub struct DateOverride {
  pub id: OverrideId,
  pub date: NaiveDate,
  pub mode: OverrideMode,
  pub reason: String,
  pub is_active: bool,
  pub source: OverrideSource,

  pub replace_weekday: Option<String>,
  pub recover_from_date: Option<NaiveDate>,
  pub periods: Vec<SchedulePeriod>,
  pub removals: Vec<PeriodId>,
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
      replace_weekday: None,
      recover_from_date: None,
      periods: Vec::new(),
      removals: Vec::new(),
    })
  }

  pub fn with_recovery_source(mut self, weekday: Option<String>, date: Option<NaiveDate>) -> Self {
    self.replace_weekday = weekday;
    self.recover_from_date = date;
    self
  }

  pub fn with_periods(mut self, periods: Vec<SchedulePeriod>, removals: Vec<PeriodId>) -> Self {
    self.periods = periods;
    self.removals = removals;
    self
  }
}

pub enum DayState {
  Empty,
  Partial,
  Normal,
}

#[derive(Debug, Serialize, Clone, Deserialize)]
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

impl std::fmt::Display for OverrideMode {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(match self {
      Self::Empty => "empty",
      Self::Modify => "modify",
      Self::Replace => "replace",
    })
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

#[derive(Clone, Debug)]
pub struct ScheduleSyncState {
  pub import_id: String,
  pub published_at: DateTime<Utc>,
  pub last_checked_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
  use pretty_assertions::assert_eq;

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

  #[test]
  fn date_override_maps_known_modes_and_sources() {
    let date = NaiveDate::from_ymd_opt(2026, 3, 18).unwrap();
    let value = DateOverride::new(
      42,
      date,
      "modify".into(),
      "Exam period".into(),
      true,
      "manual".into(),
    )
    .unwrap();

    assert_eq!(value.id.0, 42);
    assert_eq!(value.date, date);
    assert!(matches!(value.mode, OverrideMode::Modify));
    assert!(matches!(value.source, OverrideSource::Manual));
    assert_eq!(value.reason, "Exam period");
    assert!(value.is_active);

    assert!(matches!(
      DateOverride::new(
        1,
        date,
        "unknown".into(),
        String::new(),
        true,
        "manual".into(),
      ),
      Err(DomainError::InvalidOverrideMode)
    ));
    assert!(matches!(
      DateOverride::new(
        1,
        date,
        "modify".into(),
        String::new(),
        true,
        "unknown".into(),
      ),
      Err(DomainError::InvalidOverrideSource)
    ));
  }

  #[test]
  fn effective_schedule_accessors_and_override_construction() {
    let date = NaiveDate::from_ymd_opt(2026, 3, 18).unwrap();
    let period = SchedulePeriod::new(
      0,
      NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
      NaiveTime::from_hms_opt(9, 20, 0).unwrap(),
    )
    .unwrap();
    let day = EffectiveScheduleDay {
      date,
      periods: vec![period.clone()],
    };
    assert_eq!(day.date(), date);
    assert_eq!(day.periods().len(), 1);
    assert_eq!(day.periods()[0].id.0, 0);

    let week = EffectiveScheduleWeek {
      days: vec![EffectiveScheduleDay {
        date,
        periods: vec![],
      }],
    };
    assert_eq!(week.days().len(), 1);

    let meta = DateOverride::new(
      7,
      date,
      "replace".into(),
      "Holiday".into(),
      true,
      "import".into(),
    )
    .unwrap();
    let value = ScheduleOverride::new(
      meta,
      Some(RecoverySource::Date { date }),
      vec![PeriodId::new(1)],
      vec![period],
    );
    assert_eq!(value.id.0, 7);
    assert!(matches!(value.mode, OverrideMode::Replace));
    assert!(matches!(value.source, OverrideSource::Import));
    assert_eq!(value.reason, "Holiday");
    assert_eq!(
      value
        .removed_periods
        .iter()
        .map(|period| period.0)
        .collect::<Vec<_>>(),
      [1]
    );
    assert_eq!(value.overridden_periods.len(), 1);
    assert!(matches!(
      value.recovery_source,
      Some(RecoverySource::Date { .. })
    ));

    let weekday_override = ScheduleOverride::new(
      DateOverride::new(8, date, "empty".into(), String::new(), false, "ocr".into()).unwrap(),
      Some(RecoverySource::Weekday {
        weekday: Weekday::Mon,
        week_type: Some(WeekType::Odd),
      }),
      vec![],
      vec![],
    );
    assert!(matches!(
      weekday_override.recovery_source,
      Some(RecoverySource::Weekday {
        weekday: Weekday::Mon,
        week_type: Some(WeekType::Odd),
      })
    ));
  }
}
