use axum_extra::headers::ETag;
use serde::Serialize;

use super::error::{CacheError, CacheResult};

pub fn hash_serializable<T: Serialize>(value: &T) -> Result<blake3::Hash, serde_json::Error> {
  let mut hasher = blake3::Hasher::new();
  serde_json::to_writer(&mut hasher, value)?;
  Ok(hasher.finalize())
}

pub fn generate_etag<T: Serialize>(value: &T) -> CacheResult<ETag> {
  let hash = hash_serializable(value).map_err(CacheError::Serialization)?;

  // The same JSON may be transmitted with different content encodings.
  format!("W/\"{}\"", hash.to_hex())
    .parse()
    .map_err(|_| CacheError::InvalidEtag)
}

#[cfg(test)]
mod tests {
  use chrono::{Datelike, NaiveDate, NaiveTime};
  use pretty_assertions::{assert_eq, assert_ne};

  use super::*;
  use crate::{
    domain::schedule::period::SchedulePeriod,
    http::dto::schedule::{ByDateResponse, ByWeekResponse, ScheduleResponse},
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
      override_: None,
    })
  }

  #[test]
  fn etag_generation_propagates_serialization_errors() {
    struct Unserializable;

    impl Serialize for Unserializable {
      fn serialize<S>(&self, _: S) -> Result<S::Ok, S::Error>
      where
        S: serde::Serializer,
      {
        Err(serde::ser::Error::custom("test serialization error"))
      }
    }

    assert!(matches!(
      generate_etag(&Unserializable),
      Err(CacheError::Serialization(error)) if error.to_string() == "test serialization error"
    ));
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

  #[test]
  fn period_lists_produce_deterministic_order_sensitive_etags() {
    let period = |id: u16, start: u32, end: u32| {
      SchedulePeriod::new(
        id,
        NaiveTime::from_hms_opt(start, 0, 0).unwrap(),
        NaiveTime::from_hms_opt(end, 0, 0).unwrap(),
      )
      .unwrap()
    };

    let sorted = vec![period(0, 8, 9), period(1, 10, 11)];

    let first = generate_etag(&sorted).unwrap();
    assert_eq!(first, generate_etag(&sorted).unwrap());

    let mut reversed = sorted.clone();
    reversed.reverse();
    assert_ne!(first, generate_etag(&reversed).unwrap());
  }
}
