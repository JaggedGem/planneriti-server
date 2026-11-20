// todo: remove this
#![allow(dead_code)]

use chrono::{NaiveDate, NaiveTime, Weekday};

use super::{GroupId, OverrideId, PeriodId};
use crate::common::serde::time::minute_precision;
use crate::domain::error::{DomainError, DomainResult};
use serde::Serialize;

#[derive(Debug, Serialize)]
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

impl SchedulePeriod {
  pub fn id(&self) -> PeriodId {
    self.id
  }

  pub fn start_time(&self) -> NaiveTime {
    self.start_time
  }

  pub fn end_time(&self) -> NaiveTime {
    self.end_time
  }
}

#[derive(Debug, Serialize)]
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
  id: OverrideId,
  date: NaiveDate,
  mode: OverrideMode,
  reason: String,
  group_id: Option<GroupId>,
  is_active: bool,
  source: OverrideSource,
}

impl DateOverride {
  pub fn id(&self) -> OverrideId {
    self.id
  }

  pub fn date(&self) -> NaiveDate {
    self.date
  }

  pub fn mode(&self) -> &OverrideMode {
    &self.mode
  }

  pub fn reason(&self) -> &str {
    &self.reason
  }

  pub fn group_id(&self) -> Option<GroupId> {
    self.group_id
  }

  pub fn is_active(&self) -> bool {
    self.is_active
  }

  pub fn source(&self) -> &OverrideSource {
    &self.source
  }
}

pub enum DayState {
  Empty,
  Partial,
  Normal,
}

#[derive(Debug, Serialize)]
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
  base_periods: Vec<SchedulePeriod>,
  applied_override: Option<AppliedOverride>,
}

impl EffectiveScheduleDay {
  pub fn date(&self) -> NaiveDate {
    self.date
  }

  pub fn periods(&self) -> &[SchedulePeriod] {
    &self.periods
  }

  pub fn base_periods(&self) -> &[SchedulePeriod] {
    &self.base_periods
  }

  pub fn applied_override(&self) -> Option<&AppliedOverride> {
    self.applied_override.as_ref()
  }
}

pub struct AppliedOverride {
  id: OverrideId,
  mode: OverrideMode,
  reason: String,
  source: OverrideSource,
  recovery_source: RecoverySource,
}

impl AppliedOverride {
  pub fn id(&self) -> OverrideId {
    self.id
  }

  pub fn mode(&self) -> &OverrideMode {
    &self.mode
  }

  pub fn reason(&self) -> &str {
    &self.reason
  }

  pub fn source(&self) -> &OverrideSource {
    &self.source
  }

  pub fn recovery_source(&self) -> &RecoverySource {
    &self.recovery_source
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
