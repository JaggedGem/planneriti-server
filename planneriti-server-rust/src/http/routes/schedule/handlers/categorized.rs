use axum::http::StatusCode;
use chrono::{Datelike, NaiveDate, TimeDelta, Utc};

use crate::{
  error::{AppError, AppResponse, AppResult},
  http::dto::schedule::{ByWeekResponse, ScheduleResponse},
  services::schedule::ScheduleService,
};

fn validate_date(date: NaiveDate) -> Result<NaiveDate, AppError> {
  if (1..=9999).contains(&date.year()) {
    Ok(date)
  } else {
    Err(AppError::bad_request(
      "The requested date is outside the supported date range",
    ))
  }
}

pub async fn get_schedule_by_date(
  date: NaiveDate,
  schedule_service: &ScheduleService,
) -> AppResult<ScheduleResponse> {
  let date = validate_date(date)?;
  let day = schedule_service
    .get_schedule_for_dates(date, date)
    .await?
    .pop()
    .ok_or_else(|| {
      AppError::bad_request("The requested date is outside the supported date range")
    })?;
  Ok(AppResponse::new(
    StatusCode::OK,
    ScheduleResponse::Date(day),
  ))
}

pub async fn get_schedule_by_week(
  offset: Option<i32>,
  anchor: Option<NaiveDate>,
  schedule_service: &ScheduleService,
) -> AppResult<ScheduleResponse> {
  let anchor = anchor.unwrap_or_else(|| Utc::now().date_naive());
  let days_since_monday = TimeDelta::days(anchor.weekday().num_days_from_monday().into());
  let week_offset = TimeDelta::weeks(offset.unwrap_or(0).into());
  let monday = anchor
    .checked_sub_signed(days_since_monday)
    .and_then(|date| date.checked_add_signed(week_offset))
    .ok_or_else(|| {
      AppError::bad_request("The requested week is outside the supported date range")
    })?;
  let monday = validate_date(monday)?;
  let sunday = validate_date(monday + TimeDelta::days(6))?;
  let days = schedule_service
    .get_schedule_for_dates(monday, sunday)
    .await?;
  Ok(AppResponse::new(
    StatusCode::OK,
    ScheduleResponse::Week(ByWeekResponse { days }),
  ))
}
