use axum::{
  Json,
  extract::{Query, State},
  http::StatusCode,
};
use axum_extra::{TypedHeader, extract::WithRejection, headers::IfNoneMatch};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::{
  common::generate_etag,
  domain::schedule::period::SchedulePeriod,
  error::{AppResponse, AppResult},
  http::{
    ScheduleState,
    dto::schedule::ScheduleResponse,
    extractors::AppQuery,
    routes::schedule::handlers::categorized::{get_schedule_by_date, get_schedule_by_week},
  },
};

#[derive(Debug, Serialize)]
pub struct DefaultScheduleResponse(Vec<SchedulePeriod>);

#[derive(Debug, Deserialize)]
pub struct ScheduleParams {
  pub date: Option<NaiveDate>,
  pub week_offset: Option<i32>,
  pub anchor_date: Option<NaiveDate>,
}

pub async fn default_schedule(
  State(schedule): State<ScheduleState>,
  if_none_match: Option<TypedHeader<IfNoneMatch>>,
) -> AppResult<Json<DefaultScheduleResponse>> {
  let schedule = schedule.service.get_default_schedule().await?;

  if let (Some(TypedHeader(client_etags)), Some(current_etag)) =
    (if_none_match, schedule.etag.clone())
    && !client_etags.precondition_passes(&current_etag)
  {
    return Ok(AppResponse::empty(StatusCode::NOT_MODIFIED).with_typed_header(current_etag));
  }

  let app_response = AppResponse::new(StatusCode::OK, Json(DefaultScheduleResponse(schedule.data)));

  match schedule.etag {
    Some(val) => Ok(app_response.with_typed_header(val)),
    None => Ok(app_response),
  }
}

pub async fn schedule(
  WithRejection(Query(params), _): AppQuery<ScheduleParams>,
  State(schedule): State<ScheduleState>,
  if_none_match: Option<TypedHeader<IfNoneMatch>>,
) -> AppResult<Json<ScheduleResponse>> {
  let response = match params.date {
    Some(date) => get_schedule_by_date(date, &schedule.service).await?,
    None => get_schedule_by_week(params.week_offset, params.anchor_date, &schedule.service).await?,
  };
  let mut response = response.map(Json);
  if let Some(body) = &response.body {
    match generate_etag(&body.0) {
      Ok(etag) => {
        if let Some(TypedHeader(client_etags)) = if_none_match
          && !client_etags.precondition_passes(&etag)
        {
          return Ok(AppResponse::empty(StatusCode::NOT_MODIFIED).with_typed_header(etag));
        }
        response = response.with_typed_header(etag);
      }
      Err(error) => tracing::warn!(%error, "Could not generate the schedule ETag"),
    }
  }
  Ok(response)
}
