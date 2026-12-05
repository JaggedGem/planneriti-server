use serde::{Deserialize, Serialize};

pub mod date_override;
pub mod period;

#[derive(Debug, Copy, Clone, Serialize, Deserialize, Eq, PartialEq, Hash)]
pub struct PeriodId(pub u16);

impl PeriodId {
  pub fn new(id: u16) -> Self {
    Self(id)
  }
}

#[derive(Debug, Copy, Clone, Serialize, Deserialize, Eq, PartialEq, Hash)]
pub struct OverrideId(pub i64);

impl OverrideId {
  pub fn new(id: i64) -> Self {
    Self(id)
  }
}

#[cfg(test)]
mod tests {
  use pretty_assertions::assert_eq;

  use super::*;

  #[test]
  fn identifiers_store_and_serialize_their_inner_value() {
    assert_eq!(PeriodId::new(3).0, 3);
    assert_eq!(OverrideId::new(7).0, 7);
    assert_eq!(
      serde_json::to_value(PeriodId::new(3)).unwrap(),
      serde_json::json!(3)
    );
  }
}
