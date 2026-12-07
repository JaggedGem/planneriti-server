use std::{fs, io::ErrorKind, path::Path};

use anyhow::{Context, Result, anyhow};
use chrono::Duration;
use serde::Deserialize;
use toml::{Table, Value};

use super::{
  AdminSessionConfig, PoolConfig, QuorumConfig, RateLimitPolicy, common::deserialize_duration,
};

const DEFAULT_PATH: &str = "config/default.toml";
const DEFAULT_TOML: &str = include_str!("../../config/default.toml");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FileConfig {
  pub database: DatabaseSettings,
  pub http: HttpSettings,
  pub admin: AdminSettings,
  pub schedule: ScheduleSettings,
  pub quorum: QuorumConfig,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DatabaseSettings {
  pub pool: PoolConfig,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HttpSettings {
  pub request_timeout_secs: u64,
  pub max_body_bytes: usize,
  pub allowed_hosts: Vec<String>,
  pub trusted_proxy_ips: Vec<String>,
  pub frontend_origin: Option<String>,
  pub rate_limits: RateLimitPolicy,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AdminSettings {
  #[serde(deserialize_with = "deserialize_duration")]
  pub session_cleanup_retry_interval: Duration,
  pub session: AdminSessionConfig,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ScheduleSettings {
  pub cache_expiry_ms: u64,
}

impl FileConfig {
  pub fn defaults() -> Self {
    toml::from_str(DEFAULT_TOML).expect("embedded configuration must match the TOML schema")
  }

  pub fn load(path: Option<&Path>) -> Result<Self> {
    let selected_path = path.unwrap_or_else(|| Path::new(DEFAULT_PATH));
    let source = match fs::read_to_string(selected_path) {
      Ok(source) => source,
      Err(error) if path.is_none() && error.kind() == ErrorKind::NotFound => {
        return Ok(Self::defaults());
      }
      Err(error) => {
        return Err(error).with_context(|| {
          format!(
            "Failed to read TOML configuration {}",
            selected_path.display()
          )
        });
      }
    };
    Self::with_overrides(&source)
      .with_context(|| format!("Invalid TOML configuration {}", selected_path.display()))
  }

  fn with_overrides(source: &str) -> Result<Self> {
    let overrides: Table = source.parse().map_err(|error: toml::de::Error| {
      // TOML errors can include the original input. Only show its position.
      if let Some(span) = error.span() {
        let prefix = &source.as_bytes()[..span.start.min(source.len())];
        let line = prefix.split(|&byte| byte == b'\n').count();
        anyhow!("Invalid TOML syntax at line {line}")
      } else {
        anyhow!("Invalid TOML syntax")
      }
    })?;
    let mut defaults = DEFAULT_TOML
      .parse()
      .expect("embedded configuration must be valid TOML");
    merge_tables(&mut defaults, overrides);
    serde_path_to_error::deserialize(defaults)
      .map_err(|error| anyhow!("Unexpected key or invalid value at {}", error.path()))
  }
}

fn merge_tables(base: &mut Table, overrides: Table) {
  for (key, value) in overrides {
    match (base.get_mut(&key), value) {
      (Some(Value::Table(base)), Value::Table(overrides)) => merge_tables(base, overrides),
      (_, value) => {
        base.insert(key, value);
      }
    }
  }
}
