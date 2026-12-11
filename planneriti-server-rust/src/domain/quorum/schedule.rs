use chrono::{NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};

use crate::domain::error::{DomainError, DomainResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "schedule_kind", rename_all = "snake_case")]
pub enum ScheduleKind {
  Exam,
  Thesis,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SchedulePayload {
  // Earlier repository versions stored empty JSON objects.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub entries: Vec<ScheduleEntry>,
}

impl SchedulePayload {
  pub(crate) fn validate_event_types(&self, schedule_kind: ScheduleKind) -> DomainResult<()> {
    for entry in &self.entries {
      let event_type = entry
        .event_type
        .ok_or(DomainError::RequiredScheduleEventType)?;
      if event_type != schedule_kind {
        return Err(DomainError::ScheduleEventTypeMismatch);
      }
    }
    Ok(())
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct ScheduleEntry {
  /// Earlier payloads may omit the type. Newly stored entries require it.
  #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
  pub event_type: Option<ScheduleKind>,
  pub group: String,
  pub date: NaiveDate,
  pub subject: String,
  pub teacher: Option<String>,
  pub room: Option<String>,
  pub subgroup: Option<String>,
  pub period: Option<u16>,
  #[serde(alias = "time", alias = "startTime")]
  pub start_time: Option<NaiveTime>,
  #[serde(alias = "endTime")]
  pub end_time: Option<NaiveTime>,
  #[serde(default, alias = "subgroupDependent")]
  pub subgroup_dependent: bool,
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::{ScheduleKind, SchedulePayload};

  #[test]
  fn reads_legacy_keys_and_serializes_typed_entries_with_snake_case_keys() {
    let mut payload: SchedulePayload = serde_json::from_value(json!({
      "entries": [{
        "group": "P-2422",
        "date": "2026-04-22",
        "subject": "Math",
        "period": 1,
        "startTime": "08:00",
        "endTime": "09:20",
        "subgroupDependent": true
      }]
    }))
    .unwrap();

    assert_eq!(payload.entries[0].event_type, None);
    payload.entries[0].event_type = Some(ScheduleKind::Thesis);
    let serialized = serde_json::to_value(payload).unwrap();
    let entry = &serialized["entries"][0];
    assert_eq!(entry["type"], "thesis");
    assert_eq!(entry["start_time"], "08:00:00");
    assert_eq!(entry["end_time"], "09:20:00");
    assert_eq!(entry["subgroup_dependent"], true);
    assert!(entry.get("startTime").is_none());
  }
}
