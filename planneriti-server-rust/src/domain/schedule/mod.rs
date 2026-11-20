use serde::Serialize;

pub mod period;

#[derive(Debug, Copy, Clone, Serialize)]
pub struct PeriodId(pub u16);

impl PeriodId {
  pub fn new(id: u16) -> Self {
    Self(id)
  }
}

#[derive(Debug, Copy, Clone)]
pub struct OverrideId(pub u16);

impl OverrideId {
  pub fn new(id: u16) -> Self {
    Self(id)
  }
}

#[derive(Debug, Copy, Clone)]
pub struct GroupId(pub u16);

impl GroupId {
  pub fn new(id: u16) -> Self {
    Self(id)
  }
}
