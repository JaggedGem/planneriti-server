use axum::http::StatusCode;
use axum_extra::headers::ETag;
use chrono::{Datelike, NaiveDate, TimeDelta, Utc};
use std::sync::Arc;

use crate::{
  common::generate_etag,
  domain::schedule::period::SchedulePeriod,
  error::{AppResponse, AppResult},
  http::dto::schedule::{ByDateResponse, ByWeekResponse, ScheduleResponse},
  services::schedule::ScheduleService,
};

pub async fn get_schedule_by_date(
  date: NaiveDate,
  schedule_service: Arc<ScheduleService>,
) -> AppResult<ByDateResponse> {
  let periods = schedule_service.get_default_schedule().await?.data;
  let response = schedule_service
    .get_schedule_by_date_with_periods(date, periods)
    .await?;

  let app_response = AppResponse::new(StatusCode::OK, response.response);

  Ok(match response.etag {
    Some(val) => app_response.with_typed_header(val),
    None => app_response,
  })
}

pub async fn get_schedule_by_week(
  offset: Option<i32>,
  anchor: Option<NaiveDate>,
  schedule_service: Arc<ScheduleService>,
) -> AppResult<ByWeekResponse> {
  let anchor = anchor.unwrap_or_else(|| Utc::now().date_naive());
  let days_since_monday = TimeDelta::days(anchor.weekday().num_days_from_monday().into());

  let week_offset = TimeDelta::weeks(offset.unwrap_or(0).into());
  let monday = anchor
    .checked_sub_signed(days_since_monday)
    .and_then(|date| date.checked_add_signed(week_offset))
    .ok_or_else(|| {
      crate::error::AppError::bad_request("The requested week is outside the supported date range")
    })?;

  let periods: Vec<SchedulePeriod> = schedule_service.get_default_schedule().await?.data;
  let mut responses: Vec<ByDateResponse> = Vec::new();
  let mut etags: Vec<Option<ETag>> = Vec::new();
  for day in monday.iter_days().take(7) {
    let cached_date = schedule_service
      .get_schedule_by_date_with_periods(day, periods.clone())
      .await?;

    responses.push(cached_date.response);
    etags.push(cached_date.etag);
  }

  let response = ByWeekResponse { days: responses };
  let etag = match generate_etag(&ScheduleResponse::Week(response.clone())) {
    Ok(val) => Some(val),
    Err(error) => {
      tracing::warn!(
        error = ?error,
        "Failed to generate etag for the week response aggregate"
      );

      None
    }
  };

  let app_response = AppResponse::new(StatusCode::OK, response);

  Ok(match etag {
    Some(val) => app_response.with_typed_header(val),
    None => app_response,
  })
}
