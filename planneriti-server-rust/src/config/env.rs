use std::{env, fmt::Display, str::FromStr};

use anyhow::{Context, Result, bail};

pub fn required(name: &str) -> Result<String> {
  let value =
    env::var(name).with_context(|| format!("Missing or invalid environment variable: {name}"))?;

  if value.trim().is_empty() {
    bail!("{name} cannot be empty");
  }

  Ok(value)
}

pub fn optional(name: &str) -> Result<Option<String>> {
  match env::var(name) {
    Ok(value) => Ok(Some(value)),
    Err(env::VarError::NotPresent) => Ok(None),
    Err(err) => Err(err).with_context(|| format!("Invalid environment variable: {name}")),
  }
}

pub fn parse<T>(name: &str) -> Result<T>
where
  T: FromStr,
  T::Err: Display + Send + Sync + 'static,
{
  required(name)?
    .parse::<T>()
    .map_err(|err| anyhow::anyhow!("Invalid {name}: {err}"))
}

pub fn parse_or<T>(name: &str, default: T) -> Result<T>
where
  T: FromStr,
  T::Err: Display + Send + Sync + 'static,
{
  match optional(name)? {
    Some(value) => value
      .parse::<T>()
      .map_err(|err| anyhow::anyhow!("Invalid {name}: {err}")),
    None => Ok(default),
  }
}

pub fn parse_bool_or(name: &str, default: bool) -> Result<bool> {
  match optional(name)? {
    Some(value) => match value.trim().to_ascii_lowercase().as_str() {
      "true" => Ok(true),
      "false" => Ok(false),
      _ => bail!("Invalid {name}: provided string was not `true` or `false`"),
    },
    None => Ok(default),
  }
}
