use crate::integrations::ceiti::{
  dto::{ApiResponse, ScheduleResponse},
  error::{CeitiError, CeitiResult},
};
use std::time::Duration;

const BASE_API_URL: &str = "https://api.orar.ceiti.md/trpc";

use reqwest::Client;

pub struct CeitiClient {
  http: Client,
}

impl Default for CeitiClient {
  fn default() -> Self {
    let http = reqwest::Client::builder()
      .timeout(Duration::from_secs(15))
      .connect_timeout(Duration::from_secs(5))
      .build()
      .unwrap_or_else(|_| reqwest::Client::new());

    Self { http }
  }
}

impl CeitiClient {
  pub fn new() -> Self {
    Self::default()
  }

  pub async fn get_default_schedule(&self) -> CeitiResult<ScheduleResponse> {
    let response = self
      .http
      .get(format!("{BASE_API_URL}/schedule.active"))
      .send()
      .await
      .map_err(|error| CeitiError::RequestFailed { error: Some(error) })?;

    let response: ApiResponse<ScheduleResponse> = response
      .error_for_status()
      .map_err(|error| CeitiError::RequestFailed { error: Some(error) })?
      .json()
      .await
      .map_err(|error| CeitiError::InvalidJson { error: Some(error) })?;

    Ok(response.result.data.json)
  }
}
