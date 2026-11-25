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

#[cfg(test)]
mod tests {
  use super::*;
  use chrono::NaiveTime;
  use pretty_assertions::assert_eq;

  fn row(number: i32, start: (u32, u32), end: (u32, u32)) -> SchedulePeriodRow {
    SchedulePeriodRow {
      number,
      start_time: NaiveTime::from_hms_opt(start.0, start.1, 0).unwrap(),
      end_time: NaiveTime::from_hms_opt(end.0, end.1, 0).unwrap(),
    }
  }

  #[test]
  fn maps_zero_based_database_rows() {
    let period = SchedulePeriod::try_from(row(0, (8, 0), (9, 20))).unwrap();
    assert_eq!(period.id.0, 0);
    assert_eq!(period.start_time, NaiveTime::from_hms_opt(8, 0, 0).unwrap());
    assert_eq!(period.end_time, NaiveTime::from_hms_opt(9, 20, 0).unwrap());
  }

  #[test]
  fn rejects_negative_and_out_of_range_period_numbers() {
    for number in [-1, i32::from(u16::MAX) + 1, i32::MAX] {
      assert!(matches!(
        SchedulePeriod::try_from(row(number, (8, 0), (9, 20))),
        Err(DomainError::InvalidPeriodNumber)
      ));
    }
  }
}
