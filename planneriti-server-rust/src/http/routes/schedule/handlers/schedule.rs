use std::sync::Arc;

use axum::{
  Json,
  extract::{Query, State},
};
use chrono::NaiveDate;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};

use crate::{
  db::Database,
  domain::schedule::period::SchedulePeriod,
  error::{AppResponse, AppResult},
  http::routes::schedule::handlers::categorized::{
    ByDateResponse, ByWeekResponse, get_schedule_by_date, get_schedule_by_week,
  },
  services::schedule::ScheduleService,
};

#[derive(Debug, Serialize)]
pub struct DefaultScheduleResponse(Vec<SchedulePeriod>);

#[derive(Debug, Deserialize)]
pub struct ScheduleParams {
  pub date: Option<NaiveDate>,
  pub week_offset: Option<i32>,
  pub anchor_date: Option<NaiveDate>,
  #[serde(alias = "group_name", alias = "groupName")]
  pub group_id: Option<String>,
}

#[derive(Serialize)]
#[serde(tag = "type")]
pub enum ScheduleResponse {
  #[serde(rename = "date")]
  Date(ByDateResponse),

  #[serde(rename = "week")]
  Week(ByWeekResponse),
}

pub async fn default_schedule(
  State(schedule_service): State<Arc<ScheduleService>>,
) -> AppResult<Json<DefaultScheduleResponse>> {
  let schedule = schedule_service.get_default_schedule().await?;

  Ok(AppResponse::new(
    StatusCode::OK,
    Json(DefaultScheduleResponse(schedule)),
  ))
}

pub async fn schedule(
  Query(params): Query<ScheduleParams>,
  State(schedule_service): State<Arc<ScheduleService>>,
  State(db): State<Database>,
) -> AppResult<Json<ScheduleResponse>> {
  if params
    .group_id
    .as_deref()
    .is_some_and(|group_id| group_id.trim().len() > 64)
  {
    return Err(crate::error::AppError::bad_request(
      "The group_id cannot exceed 64 characters",
    ));
  }
  match params.date {
    Some(date) => {
      let data = get_schedule_by_date(date, &params.group_id, &db, schedule_service).await?;

      Ok(AppResponse::new(
        data.status,
        Json(ScheduleResponse::Date(data.body)),
      ))
    }
    None => {
      let data = get_schedule_by_week(
        params.week_offset,
        params.anchor_date,
        params.group_id,
        &db,
        schedule_service,
      )
      .await?;

      Ok(AppResponse::new(
        data.status,
        Json(ScheduleResponse::Week(data.body)),
      ))
    }
  }
}
