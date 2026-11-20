use crate::{
  db::models::schedule::SchedulePeriodRow,
  domain::{
    error::{DomainError, DomainResult},
    schedule::{PeriodId, period::SchedulePeriod},
  },
};

impl TryFrom<SchedulePeriodRow> for SchedulePeriod {
  type Error = DomainError;

  fn try_from(value: SchedulePeriodRow) -> DomainResult<Self> {
    let id = u16::try_from(value.number).map_err(|_| DomainError::InvalidPeriodNumber)?;
    Ok(Self {
      id: PeriodId::new(id),
      start_time: value.start_time,
      end_time: value.end_time,
    })
  }
}
