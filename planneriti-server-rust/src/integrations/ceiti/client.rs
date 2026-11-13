use reqwest::get;

use crate::integrations::ceiti::{
  dto::{ApiResponse, ScheduleResponse},
  error::{CeitiError, CeitiResult},
};

const BASE_API_URL: &str = "https://api.orar.ceiti.md/trpc";

pub struct CeitiClient {}

impl CeitiClient {
  pub async fn get_schedule() -> CeitiResult<ScheduleResponse> {
    let response: ApiResponse<ScheduleResponse> =
      match get(BASE_API_URL.to_owned() + "/schedule.active").await {
        Ok(response) => match response.json().await {
          Ok(val) => val,
          Err(error) => return Err(CeitiError::InvalidJson { error: Some(error) }),
        },

        Err(error) => return Err(CeitiError::RequestFailed { error: Some(error) }),
      };

    Ok(response.result.data.json)
  }
}
