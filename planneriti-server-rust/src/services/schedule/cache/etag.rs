use axum_extra::headers::ETag;

use crate::domain::error::DomainError;
use crate::http::dto::schedule::ScheduleResponse;
use crate::services::schedule::cache::error::ScheduleCacheResult;

pub fn generate_etag(response: &ScheduleResponse) -> ScheduleCacheResult<ETag> {
  let bytes = serde_json::to_vec(response).map_err(|_| DomainError::InvalidScheduleResponse)?;

  let hash = blake3::hash(&bytes);

  Ok(
    format!("\"{}\"", hash.to_hex())
      .parse()
      .map_err(|_| DomainError::InvalidEtag)?,
  )
}

#[cfg(test)]
mod tests {
  use chrono::{Datelike, NaiveDate, NaiveTime};
  use pretty_assertions::{assert_eq, assert_ne};

  use super::*;
  use crate::{
    domain::schedule::period::SchedulePeriod,
    http::dto::schedule::{ByDateResponse, ByWeekResponse},
  };

  fn date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 3, 18).unwrap()
  }

  fn response(period_start: u32) -> ScheduleResponse {
    ScheduleResponse::Date(ByDateResponse {
      date: date(),
      weekday: date().weekday(),
      periods: vec![
        SchedulePeriod::new(
          0,
          NaiveTime::from_hms_opt(period_start, 0, 0).unwrap(),
          NaiveTime::from_hms_opt(period_start + 1, 0, 0).unwrap(),
        )
        .unwrap(),
      ],
      r#override: None,
    })
  }

  #[test]
  fn etags_are_deterministic_quoted_hashes() {
    let first = generate_etag(&response(8)).unwrap();
    let second = generate_etag(&response(8)).unwrap();
    assert_eq!(first, second);

    let third = generate_etag(&response(9)).unwrap();
    assert_ne!(first, third);
  }

  #[test]
  fn date_and_week_responses_produce_distinct_etags() {
    let date_etag = generate_etag(&response(8)).unwrap();
    let week_etag = generate_etag(&ScheduleResponse::Week(ByWeekResponse {
      days: match response(8) {
        ScheduleResponse::Date(day) => vec![day],
        ScheduleResponse::Week(_) => unreachable!(),
      },
    }))
    .unwrap();

    assert_ne!(date_etag, week_etag);
  }
}
