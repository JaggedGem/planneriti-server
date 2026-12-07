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

  pub fn list_or(&self, name: &str, default: Vec<String>) -> Result<Vec<String>> {
    match self.optional(name)? {
      Some(value) => Ok(
        value
          .split(',')
          .map(str::trim)
          .filter(|value| !value.is_empty())
          .map(str::to_owned)
          .collect(),
      ),
      None => Ok(default),
    }
  }
}

#[cfg(test)]
mod tests {
  use std::collections::BTreeMap;

  use pretty_assertions::assert_eq;

  use super::Environment;

  fn environment(values: &[(&str, &str)]) -> Environment<'static> {
    let values: BTreeMap<String, String> = values
      .iter()
      .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
      .collect();
    Environment(Box::leak(Box::new(move |name: &str| {
      Ok(values.get(name).cloned())
    })))
  }

  #[test]
  fn optional_and_required_read_the_expected_variable() {
    let env = environment(&[("SET", "value"), ("EMPTY", ""), ("BLANK", "   ")]);
    assert_eq!(env.optional("SET").unwrap().as_deref(), Some("value"));
    assert_eq!(env.optional("ABSENT").unwrap(), None);
    assert_eq!(env.required("SET").unwrap(), "value");
    for name in ["EMPTY", "BLANK", "ABSENT"] {
      let error = env.required(name).unwrap_err().to_string();
      assert!(error.contains(name), "{error}");
    }
  }

  #[test]
  fn parse_or_uses_defaults_and_redacts_invalid_values() {
    let env = environment(&[("NUMBER", "42"), ("INVALID", "secret-value")]);
    assert_eq!(env.parse_or("NUMBER", 7_u16).unwrap(), 42);
    assert_eq!(env.parse_or("ABSENT", 7_u16).unwrap(), 7);
    let error = env.parse_or::<u16>("INVALID", 7).unwrap_err().to_string();
    assert_eq!(error, "Invalid INVALID");
    assert!(!error.contains("secret-value"));
  }

  #[test]
  fn list_trims_and_drops_empty_entries() {
    let env = environment(&[("ITEMS", " first , second ,, , third "), ("BLANK", " , ")]);
    assert_eq!(
      env.list_or("ITEMS", Vec::new()).unwrap(),
      ["first".to_owned(), "second".to_owned(), "third".to_owned()]
    );
    assert!(
      env
        .list_or("BLANK", vec!["fallback".into()])
        .unwrap()
        .is_empty()
    );
    assert_eq!(
      env.list_or("ABSENT", vec!["fallback".into()]).unwrap(),
      ["fallback"]
    );
  }
}
