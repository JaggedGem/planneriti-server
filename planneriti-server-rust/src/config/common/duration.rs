use anyhow::{Result, ensure};
use chrono::Duration;
use duration_str::parse_chrono;

use crate::config::Environment;

/// Reads a required variable and parses it as a human-readable duration such as
/// `30m`, `8h` or `30d`. The offending value is never echoed in the error.
pub fn required_duration(env: &Environment<'_>, name: &str) -> Result<Duration> {
  let value = env.required(name)?;

  parse_chrono(&value)
    .map_err(|_| anyhow::anyhow!("Invalid {name}: expected a duration such as 30m, 8h or 30d"))
}

pub fn bounded_duration(env: &Environment<'_>, name: &str) -> Result<Duration> {
  let duration = required_duration(env, name)?;
  ensure!(
    (Duration::seconds(1)..=Duration::days(3650)).contains(&duration),
    "{name} must be between 1 second and 3650 days"
  );
  Ok(duration)
}
