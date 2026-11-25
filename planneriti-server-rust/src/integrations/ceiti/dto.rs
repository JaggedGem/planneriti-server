use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
pub struct ApiResponse<T> {
  pub result: ApiResult<T>,
}

#[derive(Debug, Deserialize)]
pub struct ApiResult<T> {
  pub data: ApiData<T>,
}

#[derive(Debug, Deserialize)]
pub struct ApiData<T> {
  pub json: T,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ScheduleResponse {
  #[serde(rename = "importId")]
  pub import_id: String,

  #[serde(rename = "publishedAt")]
  pub published_at: DateTime<Utc>,

  pub periods: Vec<PeriodResponse>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PeriodResponse {
  pub number: u16,

  #[serde(rename = "startTime")]
  pub start_time: String,

  #[serde(rename = "endTime")]
  pub end_time: String,
}

#[cfg(test)]
mod tests {
  use pretty_assertions::assert_eq;
  use serde_json::json;

  use super::*;

  #[test]
  fn deserializes_the_trpc_envelope_and_camel_case_fields() {
    let raw = r#"{
      "result": {
        "data": {
          "json": {
            "importId": "abc",
            "publishedAt": "2026-03-18T10:00:00Z",
            "periods": [{"number": 1, "startTime": "08:00", "endTime": "09:20"}]
          }
        }
      }
    }"#;

    let response: ApiResponse<ScheduleResponse> = serde_json::from_str(raw).unwrap();
    let schedule = response.result.data.json;

    assert_eq!(schedule.import_id, "abc");
    assert_eq!(schedule.periods.len(), 1);
    assert_eq!(schedule.periods[0].number, 1);
    assert_eq!(schedule.periods[0].start_time, "08:00");
    assert_eq!(schedule.periods[0].end_time, "09:20");
  }

  #[test]
  fn rejects_payloads_missing_required_fields() {
    for raw in [
      r#"{"result":{"data":{"json":{"importId":"abc","periods":[]}}}}"#,
      r#"{"result":{"data":{"json":{"importId":"abc","publishedAt":"2026-03-18T10:00:00Z"}}}}"#,
      r#"{"result":{"data":{"json":{"importId":"abc","publishedAt":"not-a-timestamp","periods":[]}}}}"#,
    ] {
      assert!(
        serde_json::from_str::<ApiResponse<ScheduleResponse>>(raw).is_err(),
        "{raw}"
      );
    }
  }

  #[test]
  fn serializes_period_responses_with_camel_case_keys() {
    let response = ScheduleResponse {
      import_id: "abc".into(),
      published_at: Utc::now(),
      periods: vec![PeriodResponse {
        number: 2,
        start_time: "09:30".into(),
        end_time: "10:50".into(),
      }],
    };

    let value = serde_json::to_value(&response).unwrap();
    assert_eq!(value["importId"], "abc");
    assert_eq!(
      value["periods"][0],
      json!({"number": 2, "startTime": "09:30", "endTime": "10:50"})
    );
  }
}
