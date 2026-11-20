use std::sync::Arc;

use axum::{Json, extract::State};
use reqwest::StatusCode;
use serde::Serialize;

use crate::{
  domain::schedule::period::SchedulePeriod,
  error::{AppError, AppResult},
  services::schedule::ScheduleService,
};

#[derive(Debug, Serialize)]
pub struct DefaultScheduleResponse(Vec<SchedulePeriod>);

pub async fn default_schedule(
  State(schedule_service): State<Arc<ScheduleService>>,
) -> AppResult<Json<DefaultScheduleResponse>> {
  let schedule = schedule_service.get_default_schedule().await?;

  Ok((StatusCode::OK, Json(DefaultScheduleResponse(schedule))))
}

pub async fn schedule() -> AppResult<()> {
  Err(AppError::NotImplemented(
    "Schedule endpoint not implemented yet",
  ))
}
