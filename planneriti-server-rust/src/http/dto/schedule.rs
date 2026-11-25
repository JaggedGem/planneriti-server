use chrono::{NaiveDate, Weekday};
use serde::Serialize;

use crate::domain::schedule::period::{OverrideMode, OverrideSource, SchedulePeriod};

#[derive(Debug, Serialize, Clone)]
pub struct OverrideResponse {
  pub id: i64,
  pub mode: OverrideMode,
  pub reason: String,
  pub source: OverrideSource,
}

#[derive(Debug, Serialize, Clone)]
pub struct ByDateResponse {
  pub date: NaiveDate,
  pub weekday: Weekday,
  pub periods: Vec<SchedulePeriod>,
  pub r#override: Option<OverrideResponse>,
}

#[derive(Debug, Serialize, Clone)]
pub struct ByWeekResponse {
  pub days: Vec<ByDateResponse>,
}

#[derive(Serialize)]
#[serde(tag = "type")]
pub enum ScheduleResponse {
  #[serde(rename = "date")]
  Date(ByDateResponse),

  #[serde(rename = "week")]
  Week(ByWeekResponse),
}
