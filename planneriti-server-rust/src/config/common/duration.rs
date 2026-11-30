use anyhow::Result;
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
