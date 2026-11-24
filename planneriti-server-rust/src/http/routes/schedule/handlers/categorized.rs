use axum::http::StatusCode;
use chrono::{Datelike, NaiveDate, TimeDelta, Utc, Weekday};
use serde::Serialize;
use std::sync::Arc;

use crate::{
  db::{Database, repositories::schedule::DateOverrideRepository},
  domain::schedule::period::{OverrideMode, OverrideSource, SchedulePeriod},
  error::{AppError, AppResponse, AppResult},
  services::schedule::ScheduleService,
};

#[derive(Debug, Serialize)]
pub struct ByDateResponse {
  date: NaiveDate,
  weekday: Weekday,
  periods: Vec<SchedulePeriod>,
  r#override: Option<OverrideResponse>,
}

#[derive(Debug, Serialize)]
pub struct OverrideResponse {
  id: i64,
  mode: OverrideMode,
  reason: String,
  source: OverrideSource,
}

pub async fn get_schedule_by_date(
  date: NaiveDate,
  db: &Database,
  schedule_service: Arc<ScheduleService>,
) -> AppResult<ByDateResponse> {
  let periods = schedule_service.get_default_schedule().await?;
  let response = get_schedule_by_date_with_periods(date, db, periods).await?;
  Ok(AppResponse::new(StatusCode::OK, response))
}

async fn get_schedule_by_date_with_periods(
  date: NaiveDate,
  db: &Database,
  mut periods: Vec<SchedulePeriod>,
) -> Result<ByDateResponse, AppError> {
  let r#override = match db.find_date_override(date).await {
    Ok(val) => val,
    Err(error) => return Err(error.into()),
  };

  match r#override {
    Some(val) if val.is_active => {
      let r#override = OverrideResponse {
        id: val.id.0,
        mode: val.mode,
        reason: val.reason,
        source: val.source,
      };

      let period_overrides = db
        .list_period_overrides_by_date_override_id(r#override.id)
        .await?;

      let period_removals = db
        .list_period_removals_by_date_override_id(r#override.id)
        .await?;

      periods.retain(|period| {
        !period_removals
          .iter()
          .any(|removed| removed.0 == period.id.0)
      });

      for period in periods.iter_mut() {
        if let Some(override_period) = period_overrides
          .iter()
          .find(|override_period| override_period.id.0 == period.id.0)
        {
          *period = override_period.clone();
        }
      }

      Ok(ByDateResponse {
        date,
        r#override: Some(r#override),
        periods,
        weekday: date.weekday(),
      })
    }
    _ => Ok(ByDateResponse {
      date,
      weekday: date.weekday(),
      periods,
      r#override: None,
    }),
  }
}

#[derive(Debug, Serialize)]
pub struct ByWeekResponse {
  days: Vec<ByDateResponse>,
}

pub async fn get_schedule_by_week(
  offset: Option<i32>,
  anchor: Option<NaiveDate>,
  db: &Database,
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

  let periods = schedule_service.get_default_schedule().await?;
  let mut days: Vec<ByDateResponse> = Vec::new();
  for day in monday.iter_days().take(7) {
    let day_schedule = get_schedule_by_date_with_periods(day, db, periods.clone()).await?;

    days.push(day_schedule);
  }

  Ok(AppResponse::new(StatusCode::OK, ByWeekResponse { days }))
}
