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
  #[serde(rename = "override")]
  pub override_: Option<OverrideResponse>,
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

#[cfg(test)]
mod tests {
  use chrono::{NaiveTime, Weekday};
  use pretty_assertions::assert_eq;

  use super::*;

  fn period() -> SchedulePeriod {
    SchedulePeriod::new(
      2,
      NaiveTime::from_hms_opt(8, 5, 42).unwrap(),
      NaiveTime::from_hms_opt(9, 25, 59).unwrap(),
    )
    .unwrap()
  }

  fn day() -> ByDateResponse {
    ByDateResponse {
      date: NaiveDate::from_ymd_opt(2026, 3, 18).unwrap(),
      weekday: Weekday::Wed,
      periods: vec![period()],
      override_: Some(OverrideResponse {
        id: 7,
        mode: OverrideMode::Modify,
        reason: "Exam period".into(),
        source: OverrideSource::Manual,
      }),
    }
  }

  #[test]
  fn serializes_date_responses() {
    let value = serde_json::to_value(ScheduleResponse::Date(day())).unwrap();
    assert_eq!(
      value,
      serde_json::json!({
        "type": "date",
        "date": "2026-03-18",
        "weekday": "Wed",
        "periods": [{"id": 2, "start_time": "08:05", "end_time": "09:25"}],
        "override": {
          "id": 7,
          "mode": "modify",
          "reason": "Exam period",
          "source": "manual"
        }
      })
    );
  }

  #[test]
  fn serializes_week_responses_and_missing_override() {
    let day = ByDateResponse {
      override_: None,
      ..day()
    };
    let value =
      serde_json::to_value(ScheduleResponse::Week(ByWeekResponse { days: vec![day] })).unwrap();

    assert_eq!(value["type"], "week");
    assert_eq!(value["days"].as_array().unwrap().len(), 1);
    assert_eq!(value["days"][0]["date"], "2026-03-18");
    assert!(value["days"][0]["override"].is_null());
  }
}
