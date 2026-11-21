use std::sync::Arc;

use axum::{
  Json, debug_handler,
  extract::{Query, State},
};
use chrono::NaiveDate;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};

use crate::{
  db::Database,
  domain::schedule::period::SchedulePeriod,
  error::AppResult,
  http::routes::schedule::handlers::categorized::{ByDateResponse, get_schedule_by_date},
  services::schedule::ScheduleService,
};

#[derive(Debug, Serialize)]
pub struct DefaultScheduleResponse(Vec<SchedulePeriod>);

#[derive(Debug, Deserialize)]
pub struct ScheduleParams {
  pub date: Option<NaiveDate>,
  pub week_offset: Option<i32>,
  pub anchor_date: Option<NaiveDate>,
  pub group_name: Option<String>,
}

#[derive(Serialize)]
#[serde(tag = "type")]
pub enum ScheduleResponse {
  #[serde(rename = "date")]
  Date(ByDateResponse),

  #[serde(rename = "week")]
  Week(()),
}

pub async fn default_schedule(
  State(schedule_service): State<Arc<ScheduleService>>,
) -> AppResult<Json<DefaultScheduleResponse>> {
  let schedule = schedule_service.get_default_schedule().await?;

  Ok((StatusCode::OK, Json(DefaultScheduleResponse(schedule))))
}

#[debug_handler(state = crate::http::AppState)]
pub async fn schedule(
  Query(params): Query<ScheduleParams>,
  State(schedule_service): State<Arc<ScheduleService>>,
  State(db): State<Database>,
) -> AppResult<Json<ScheduleResponse>> {
  match params.date {
    Some(date) => {
      let data = get_schedule_by_date(date, params.group_name, &db, schedule_service).await?;

      Ok((data.0, Json(ScheduleResponse::Date(data.1))))
    }
    None => Err(crate::error::AppError::NotImplemented(
      "Week schedule fetching not implemented yet",
    )),
  }
}
