use crate::{
  db::models::schedule::SchedulePeriodRow,
  domain::schedule::{PeriodId, period::SchedulePeriod},
};

impl From<SchedulePeriodRow> for SchedulePeriod {
  fn from(value: SchedulePeriodRow) -> Self {
    Self {
      id: PeriodId::new(value.number as u16), // todo: check this assertion again
      start_time: value.start_time,
      end_time: value.end_time,
    }
  }
}
