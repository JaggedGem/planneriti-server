use anyhow::{Result, ensure};
use chrono::Duration;
use duration_str::parse_chrono;
use serde::{Deserialize, Deserializer, de::Error};

use crate::config::Environment;

const EXPECTED_DURATION: &str = "expected a duration such as 30m, 8h or 30d";

pub fn deserialize_duration<'de, D: Deserializer<'de>>(
  deserializer: D,
) -> Result<Duration, D::Error> {
  let value = String::deserialize(deserializer)?;
  parse_chrono(value).map_err(|_| D::Error::custom(EXPECTED_DURATION))
}

pub fn duration_or(env: &Environment<'_>, name: &str, default: Duration) -> Result<Duration> {
  match env.optional(name)? {
    Some(value) => {
      parse_chrono(value).map_err(|_| anyhow::anyhow!("Invalid {name}: {EXPECTED_DURATION}"))
    }
    None => Ok(default),
  }
}

pub fn bounded_duration_or(
  env: &Environment<'_>,
  name: &str,
  key: &str,
  default: Duration,
) -> Result<Duration> {
  let duration = duration_or(env, name, default)?;
  ensure!(
    (Duration::seconds(1)..=Duration::days(3650)).contains(&duration),
    "{key} ({name}) must be between 1 second and 3650 days"
  );
  Ok(duration)
}
