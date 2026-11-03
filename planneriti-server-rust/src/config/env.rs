use std::{env, str::FromStr};

use anyhow::{Result, bail};

// A reader keeps configuration tests isolated; mutating process environment is unsafe
// once Tokio or the test runner has started threads.
pub(super) struct Environment<'a>(pub &'a dyn Fn(&str) -> Result<Option<String>>);

pub(super) fn system(name: &str) -> Result<Option<String>> {
  match env::var(name) {
    Ok(value) => Ok(Some(value)),
    Err(env::VarError::NotPresent) => Ok(None),
    Err(_) => bail!("Invalid environment variable: {name}"),
  }
}

impl Environment<'_> {
  pub fn optional(&self, name: &str) -> Result<Option<String>> {
    (self.0)(name)
  }

  pub fn required(&self, name: &str) -> Result<String> {
    match self.optional(name)? {
      Some(value) if !value.trim().is_empty() => Ok(value),
      _ => bail!("{name} is required and cannot be empty"),
    }
  }

  pub fn parse_or<T: FromStr>(&self, name: &str, default: T) -> Result<T> {
    match self.optional(name)? {
      // Parser errors may contain the input (including credentials). Only name
      // the offending variable in startup errors.
      Some(value) => value.parse().map_err(|_| anyhow::anyhow!("Invalid {name}")),
      None => Ok(default),
    }
  }

  pub fn list(&self, name: &str) -> Result<Vec<String>> {
    Ok(
      self
        .optional(name)?
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect(),
    )
  }
}
