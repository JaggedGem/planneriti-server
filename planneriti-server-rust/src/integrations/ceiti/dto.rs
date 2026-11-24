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
