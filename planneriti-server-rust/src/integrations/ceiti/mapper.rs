use std::collections::HashSet;

use chrono::NaiveTime;

use crate::{
  domain::{
    error::{DomainError, DomainResult},
    schedule::period::SchedulePeriod,
  },
  integrations::ceiti::dto::{PeriodResponse, ScheduleResponse},
};

impl TryFrom<PeriodResponse> for SchedulePeriod {
  type Error = DomainError;

  fn try_from(period: PeriodResponse) -> DomainResult<Self> {
    if period.number == 0 {
      return Err(DomainError::InvalidPeriodNumber);
    }

    let start_time = NaiveTime::parse_from_str(&period.start_time, "%H:%M")
      .map_err(|_| DomainError::InvalidTimeFormat)?;
    let end_time = NaiveTime::parse_from_str(&period.end_time, "%H:%M")
      .map_err(|_| DomainError::InvalidTimeFormat)?;

    SchedulePeriod::new(
      period
        .number
        .checked_sub(1)
        .ok_or(DomainError::InvalidPeriodNumber)?,
      start_time,
      end_time,
    )
  }
}

pub fn try_into_domain(response: ScheduleResponse) -> DomainResult<Vec<SchedulePeriod>> {
  let mut period_ids = HashSet::new();
  let mut periods = Vec::with_capacity(response.periods.len());
  for period in response.periods {
    let period = SchedulePeriod::try_from(period)?;
    if !period_ids.insert(period.id.0) {
      return Err(DomainError::DuplicatePeriodNumber);
    }
    periods.push(period);
  }
  Ok(periods)
}

#[cfg(test)]
mod tests {
  use super::*;
  use chrono::Utc;
  use pretty_assertions::assert_eq;

  #[test]
  fn period_numbers_are_zero_based() {
    let response = ScheduleResponse {
      import_id: "test".to_string(),
      published_at: Utc::now(),
      periods: vec![PeriodResponse {
        number: 1,
        start_time: "08:00".to_string(),
        end_time: "09:20".to_string(),
      }],
    };

    let periods = try_into_domain(response).unwrap();

    assert_eq!(periods.len(), 1);
    assert_eq!(periods[0].id.0, 0);
  }

  #[test]
  fn period_mapping_rejects_every_invalid_period_field() {
    for (period, expected) in [
      (
        PeriodResponse {
          number: 0,
          start_time: "08:00".into(),
          end_time: "09:20".into(),
        },
        DomainError::InvalidPeriodNumber,
      ),
      (
        PeriodResponse {
          number: 1,
          start_time: "08:XX".into(),
          end_time: "09:20".into(),
        },
        DomainError::InvalidTimeFormat,
      ),
      (
        PeriodResponse {
          number: 1,
          start_time: "09:20".into(),
          end_time: "08:00".into(),
        },
        DomainError::InvalidStartEndTime,
      ),
    ] {
      assert!(matches!(
        SchedulePeriod::try_from(period),
        Err(error) if std::mem::discriminant(&error) == std::mem::discriminant(&expected)
      ));
    }
  }

  #[test]
  fn period_mapping_maps_all_periods_and_empty_lists() {
    let response = ScheduleResponse {
      import_id: "empty".into(),
      published_at: Utc::now(),
      periods: vec![],
    };
    assert!(try_into_domain(response).unwrap().is_empty());

    let response = ScheduleResponse {
      import_id: "two".into(),
      published_at: Utc::now(),
      periods: vec![
        PeriodResponse {
          number: 1,
          start_time: "08:00".into(),
          end_time: "09:20".into(),
        },
        PeriodResponse {
          number: 3,
          start_time: "10:00".into(),
          end_time: "11:20".into(),
        },
      ],
    };
    let periods = try_into_domain(response).unwrap();
    assert_eq!(
      periods.iter().map(|period| period.id.0).collect::<Vec<_>>(),
      [0, 2]
    );
  }

  #[test]
  fn period_mapping_rejects_duplicate_period_numbers() {
    let response = ScheduleResponse {
      import_id: "duplicate".into(),
      published_at: Utc::now(),
      periods: vec![
        PeriodResponse {
          number: 1,
          start_time: "08:00".into(),
          end_time: "09:20".into(),
        },
        PeriodResponse {
          number: 2,
          start_time: "09:30".into(),
          end_time: "10:50".into(),
        },
        PeriodResponse {
          number: 1,
          start_time: "11:00".into(),
          end_time: "12:20".into(),
        },
      ],
    };

    assert!(matches!(
      try_into_domain(response),
      Err(DomainError::DuplicatePeriodNumber)
    ));
  }
}
