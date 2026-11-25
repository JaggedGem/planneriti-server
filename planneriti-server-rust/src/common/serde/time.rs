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

#[cfg(test)]
mod tests {
  use super::minute_precision;
  use chrono::NaiveTime;
  use pretty_assertions::assert_eq;
  use serde::{Deserialize, Serialize};

  #[derive(Debug, Serialize, Deserialize)]
  struct Timed {
    #[serde(with = "minute_precision")]
    time: NaiveTime,
  }

  #[test]
  fn round_trips_with_minute_precision() {
    let value = Timed {
      time: NaiveTime::from_hms_opt(8, 5, 42).unwrap(),
    };
    let json = serde_json::to_value(&value).unwrap();
    assert_eq!(json, serde_json::json!({"time": "08:05"}));

    let parsed: Timed = serde_json::from_value(json).unwrap();
    assert_eq!(parsed.time, NaiveTime::from_hms_opt(8, 5, 0).unwrap());
  }

  #[test]
  fn rejects_invalid_time_strings() {
    for value in [
      serde_json::json!({"time": "08:XX"}),
      serde_json::json!({"time": "08:05:00"}),
      serde_json::json!({"time": 805}),
    ] {
      assert!(serde_json::from_value::<Timed>(value).is_err());
    }
  }
}
