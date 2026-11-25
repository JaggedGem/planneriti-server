use std::sync::Arc;

use axum::{
  Json,
  extract::{Query, State},
};
use axum_extra::{
  TypedHeader,
  headers::{ETag, HeaderMapExt, IfNoneMatch},
};
use chrono::NaiveDate;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};

use crate::{
  db::Database,
  domain::schedule::period::SchedulePeriod,
  error::{AppResponse, AppResult},
  http::{
    ScheduleState,
    dto::schedule::ScheduleResponse,
    routes::schedule::handlers::categorized::{get_schedule_by_date, get_schedule_by_week},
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
}

pub async fn default_schedule(
  State(schedule_service): State<Arc<ScheduleService>>,
  if_none_match: Option<TypedHeader<IfNoneMatch>>,
) -> AppResult<Json<DefaultScheduleResponse>> {
  let schedule = schedule_service.get_default_schedule().await?;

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
  Query(params): Query<ScheduleParams>,
  State(schedule): State<ScheduleState>,
  State(db): State<Database>,
  if_none_match: Option<TypedHeader<IfNoneMatch>>,
) -> AppResult<Json<ScheduleResponse>> {
  match params.date {
    Some(date) => {
      let data = get_schedule_by_date(date, &db, schedule.service, schedule.cache).await?;

      if let (Some(TypedHeader(client_etags)), Some(current_etag)) =
        (if_none_match, data.headers.typed_get::<ETag>())
        && !client_etags.precondition_passes(&current_etag)
      {
        return Ok(AppResponse::empty(StatusCode::NOT_MODIFIED).with_headers(data.headers));
      }

      Ok(data.map(|body| Json(ScheduleResponse::Date(body))))
    }
    None => {
      let data = get_schedule_by_week(
        params.week_offset,
        params.anchor_date,
        &db,
        schedule.service,
        schedule.cache,
      )
      .await?;

      if let (Some(TypedHeader(client_etags)), Some(current_etag)) =
        (if_none_match, data.headers.typed_get::<ETag>())
        && !client_etags.precondition_passes(&current_etag)
      {
        return Ok(AppResponse::empty(StatusCode::NOT_MODIFIED).with_headers(data.headers));
      }

      Ok(data.map(|body| Json(ScheduleResponse::Week(body))))
    }
  }
}
