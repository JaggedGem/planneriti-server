pub mod minute_precision {
  use chrono::NaiveTime;
  use serde::{Deserialize, Deserializer, Serializer};

  const FORMAT: &str = "%H:%M";

  pub fn serialize<S>(time: &NaiveTime, serializer: S) -> Result<S::Ok, S::Error>
  where
    S: Serializer,
  {
    serializer.serialize_str(&time.format(FORMAT).to_string())
  }

  pub fn deserialize<'de, D>(deserializer: D) -> Result<NaiveTime, D::Error>
  where
    D: Deserializer<'de>,
  {
    let s = String::deserialize(deserializer)?;
    NaiveTime::parse_from_str(&s, FORMAT).map_err(serde::de::Error::custom)
  }
}
