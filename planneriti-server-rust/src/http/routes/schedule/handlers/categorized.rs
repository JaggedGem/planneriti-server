use axum::http::StatusCode;
use chrono::{Datelike, NaiveDate, NaiveTime, TimeDelta, Utc, Weekday};
use serde::Serialize;
use std::sync::Arc;

use crate::{
  db::{Database, repositories::schedule::DateOverrideRepository},
  domain::{
    error::DomainError,
    schedule::period::{OverrideMode, OverrideSource, SchedulePeriod},
  },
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
  group_id: &Option<String>,
  db: &Database,
  schedule_service: Arc<ScheduleService>,
) -> AppResult<ByDateResponse> {
  let periods = schedule_service.get_default_schedule().await?;
  let response = get_schedule_by_date_with_periods(date, group_id, db, periods).await?;
  Ok(AppResponse::new(StatusCode::OK, response))
}

async fn get_schedule_by_date_with_periods(
  date: NaiveDate,
  group_id: &Option<String>,
  db: &Database,
  mut periods: Vec<SchedulePeriod>,
) -> Result<ByDateResponse, AppError> {
  let r#override = match db.find_date_override(date, group_id.as_deref()).await {
    Ok(val) => val,
    Err(error) => return Err(error.into()),
  };

  match r#override {
    Some(val) if val.is_active.unwrap_or(true) => {
      let r#override = OverrideResponse {
        id: val.id,
        mode: OverrideMode::try_from(val.mode)?,
        reason: val.reason,
        source: OverrideSource::try_from(val.source)?,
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
          .any(|removed| removed.period_index == i32::from(period.id.0))
      });

      for period in periods.iter_mut() {
        if let Some(override_period) = period_overrides
          .iter()
          .find(|override_period| override_period.period_index == i32::from(period.id.0))
        {
          let start_time = NaiveTime::parse_from_str(&override_period.start_time, "%H:%M")
            .map_err(|_| DomainError::InvalidTimeFormat)?;

          let end_time = NaiveTime::parse_from_str(&override_period.end_time, "%H:%M")
            .map_err(|_| DomainError::InvalidTimeFormat)?;

          *period = SchedulePeriod::new(period.id.0, start_time, end_time)?;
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
  group_id: Option<String>,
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
    let day_schedule =
      get_schedule_by_date_with_periods(day, &group_id, db, periods.clone()).await?;

    days.push(day_schedule);
  }

  Ok(AppResponse::new(StatusCode::OK, ByWeekResponse { days }))
}
