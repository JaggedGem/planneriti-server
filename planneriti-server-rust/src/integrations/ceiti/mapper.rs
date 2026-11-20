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
    let start_time = NaiveTime::parse_from_str(&period.start_time, "%H:%M")
      .map_err(|_| DomainError::InvalidTimeFormat)?;
    let end_time = NaiveTime::parse_from_str(&period.end_time, "%H:%M")
      .map_err(|_| DomainError::InvalidTimeFormat)?;

    SchedulePeriod::new(period.number, start_time, end_time)
  }
}

pub fn try_into_domain(response: ScheduleResponse) -> DomainResult<Vec<SchedulePeriod>> {
  let mapping: DomainResult<Vec<SchedulePeriod>> = response
    .periods
    .into_iter()
    .map(SchedulePeriod::try_from)
    .collect();

  mapping
}
