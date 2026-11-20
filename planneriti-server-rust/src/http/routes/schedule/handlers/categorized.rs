use axum::{
  Json,
  extract::{Path, Query, State},
  http::StatusCode,
};
use chrono::{Datelike, NaiveDate, NaiveTime, Weekday};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::{
  db::{Database, repositories::schedule::DateOverrideRepository},
  domain::{
    error::DomainError,
    schedule::period::{OverrideMode, OverrideSource, SchedulePeriod},
  },
  error::AppResult,
  services::schedule::ScheduleService,
};

#[derive(Debug, Deserialize)]
pub struct CategoryParams {
  group_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ByDateResponse {
  date: NaiveDate,
  weekday: Weekday,
  schedule: Vec<SchedulePeriod>,
  r#override: Option<OverrideResponse>,
}

#[derive(Debug, Serialize)]
pub struct OverrideResponse {
  id: i64,
  mode: OverrideMode,
  reason: String,
  source: OverrideSource,
}

pub async fn by_date(
  Path(date): Path<NaiveDate>,
  Query(params): Query<CategoryParams>,
  State(db): State<Database>,
  State(schedule_service): State<Arc<ScheduleService>>,
) -> AppResult<Json<ByDateResponse>> {
  let r#override = match db
    .find_date_override(date, params.group_name.as_deref())
    .await
  {
    Ok(val) => val,
    Err(error) => return Err(error.into()),
  };

  let mut schedule = schedule_service.get_default_schedule().await?;

  match r#override {
    Some(val) => {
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

      schedule.retain(|period| {
        !period_removals
          .iter()
          .any(|removed| removed.period_index == period.id.0 as i16)
      });

      for period in schedule.iter_mut() {
        if let Some(override_period) = period_overrides
          .iter()
          .find(|override_period| override_period.period_index == period.id.0 as i16)
        {
          period.start_time = NaiveTime::parse_from_str(&override_period.start_time, "%H:%M")
            .map_err(|_| DomainError::InvalidTimeFormat)?;

          period.end_time = NaiveTime::parse_from_str(&override_period.end_time, "%H:%M")
            .map_err(|_| DomainError::InvalidTimeFormat)?;
        }
      }

      Ok((
        StatusCode::OK,
        Json(ByDateResponse {
          date,
          r#override: Some(r#override),
          schedule,
          weekday: date.weekday(),
        }),
      ))
    }
    None => Ok((
      StatusCode::OK,
      Json(ByDateResponse {
        date,
        weekday: date.weekday(),
        schedule,
        r#override: None,
      }),
    )),
  }
}
