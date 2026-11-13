#![allow(dead_code)]

use chrono::{NaiveDate, NaiveTime, Weekday};

use crate::domain::schedule::{
  OverrideId, PeriodId,
  period::{OverrideMode, OverrideSource},
};

pub struct Period {
  id: PeriodId,
  start: NaiveTime,
  end: NaiveTime,
}

pub struct Override {
  id: OverrideId,
  mode: OverrideMode,
  reason: String,
  source: OverrideSource,
  active: bool,
}

pub struct Response {
  date: NaiveDate,
  weekday: Weekday,
  schedule: Vec<Period>,
  r#override: Override,
}
