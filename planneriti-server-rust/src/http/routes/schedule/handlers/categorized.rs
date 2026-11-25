use axum::http::StatusCode;
use axum_extra::headers::ETag;
use chrono::{Datelike, NaiveDate, TimeDelta, Utc};
use std::sync::Arc;

use crate::{
  db::{Database, repositories::schedule::DateOverrideRepository},
  domain::schedule::period::SchedulePeriod,
  error::{AppError, AppResponse, AppResult},
  http::{
    dto::schedule::{ByDateResponse, ByWeekResponse, OverrideResponse, ScheduleResponse},
    routes::schedule::handlers::CachedDate,
  },
  services::schedule::{
    ScheduleService,
    cache::{ScheduleCache, generate_etag},
  },
};

// todo: maybe move cache responsibility to schedule_service
pub async fn get_schedule_by_date(
  date: NaiveDate,
  db: &Database,
  schedule_service: Arc<ScheduleService>,
  schedule_cache: ScheduleCache,
) -> AppResult<ByDateResponse> {
  let periods = schedule_service.get_default_schedule().await?.data;
  let response = get_schedule_by_date_with_periods(date, db, schedule_cache, periods).await?;

  let app_response = AppResponse::new(StatusCode::OK, response.response);

  Ok(match response.etag {
    Some(val) => app_response.with_typed_header(val),
    None => app_response,
  })
}

async fn get_schedule_by_date_with_periods(
  date: NaiveDate,
  db: &Database,
  schedule_cache: ScheduleCache,
  mut periods: Vec<SchedulePeriod>,
) -> Result<CachedDate, AppError> {
  if let Some(res) = schedule_cache.get_base(date).await {
    return Ok(CachedDate {
      response: res.schedule.clone(),
      etag: Some(res.etag.clone()),
    });
  }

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

      let response = ByDateResponse {
        date,
        r#override: Some(r#override),
        periods,
        weekday: date.weekday(),
      };

      let etag = match schedule_cache.insert_base(date, response.clone()).await {
        Ok(val) => Some(val),
        Err(error) => {
          tracing::warn!(
            error = ?error,
            "Response could not be cached"
          );

          None
        }
      };

      Ok(CachedDate { response, etag })
    }
    _ => {
      let response = ByDateResponse {
        date,
        weekday: date.weekday(),
        periods,
        r#override: None,
      };

      let etag = match schedule_cache.insert_base(date, response.clone()).await {
        Ok(val) => Some(val),
        Err(error) => {
          tracing::warn!(
            error = ?error,
            "Response could not be cached"
          );

          None
        }
      };

      Ok(CachedDate { response, etag })
    }
  }
}

pub async fn get_schedule_by_week(
  offset: Option<i32>,
  anchor: Option<NaiveDate>,
  db: &Database,
  schedule_service: Arc<ScheduleService>,
  schedule_cache: ScheduleCache,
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
    let cached_date =
      get_schedule_by_date_with_periods(day, db, schedule_cache.clone(), periods.clone()).await?;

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
