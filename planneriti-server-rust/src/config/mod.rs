mod common;
mod database;
mod env;
mod file;
mod http;
pub mod quorum;

use anyhow::{Result, bail, ensure};
use chrono::Duration;
use dotenvy::{dotenv, from_path};
use env::Environment;
use file::FileConfig;
use secrecy::SecretString;
use serde::Deserialize;
use std::{io::ErrorKind, net::IpAddr, path::Path};

pub use database::{DatabaseConfig, PoolConfig, PostgresTls};
pub(crate) use http::authority_host;
pub use http::{AdminSessionRateLimit, HttpConfig, RateLimit, RateLimitPolicy};
pub use quorum::QuorumConfig;

use crate::{
  config::common::{bounded_duration_or, deserialize_duration},
  services::admin::credentials::{MAX_USERNAME_BYTES, parse_password_hash},
};

#[derive(Debug, Clone)]
pub struct Config {
  pub database: DatabaseConfig,
  pub security: SecurityConfig,
  pub server: ServerConfig,
  pub http: HttpConfig,
  pub admin: AdminConfig,
  pub quorum: QuorumConfig,
  pub production: bool,
  pub schedule_expiry_ms: u64,
  pub cleanup_retry_interval: Duration,
}

#[derive(Debug, Clone)]
pub struct SecurityConfig {
  pub api_key: SecretString,
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
  pub host: IpAddr,
  pub port: u16,
}

#[derive(Clone, Debug)]
pub struct AdminConfig {
  pub auth: AdminAuthConfig,
  pub session: AdminSessionConfig,
}

#[derive(Clone, Debug)]
pub struct AdminAuthConfig {
  pub username: String,
  pub password_hash: SecretString,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdminSessionConfig {
  #[serde(deserialize_with = "deserialize_duration")]
  pub idle_timeout: Duration,
  #[serde(deserialize_with = "deserialize_duration")]
  pub max_lifetime: Duration,
  #[serde(deserialize_with = "deserialize_duration")]
  pub retention: Duration,
  #[serde(deserialize_with = "deserialize_duration")]
  pub last_used_update_interval: Duration,
  pub max_active_sessions: i64,
}

impl Config {
  /// Load dotenv before starting any threads; use `from_env` for read-only access.
  pub fn load(path: Option<&Path>) -> Result<Self> {
    Self::load_with_config(path, None)
  }

  pub fn load_with_config(env_path: Option<&Path>, config_path: Option<&Path>) -> Result<Self> {
    match env_path {
      Some(path) => {
        from_path(path).map_err(|_| anyhow::anyhow!("Failed to load environment file"))?;
      }
      None => match dotenv() {
        Ok(_) => {}
        Err(dotenvy::Error::Io(err)) if err.kind() == ErrorKind::NotFound => {}
        Err(_) => bail!("Failed to load environment file"),
      },
    }
    Self::from_source(env::system, FileConfig::load(config_path)?)
  }

  pub fn from_env() -> Result<Self> {
    Self::from_source(env::system, FileConfig::load(None)?)
  }

  fn from_source(read: impl Fn(&str) -> Result<Option<String>>, file: FileConfig) -> Result<Self> {
    let env = Environment(&read);
    let production = match env.optional("APP_ENV")?.as_deref().unwrap_or("development") {
      "development" => false,
      "production" => true,
      _ => bail!("APP_ENV must be development or production"),
    };
    let debug = env.parse_or("DEBUG", false)?;
    ensure!(!production || !debug, "DEBUG must be false in production");
    let api_key = env.required("API_KEY")?;
    ensure!(
      api_key.is_ascii() && api_key.bytes().all(|byte| byte.is_ascii_graphic()),
      "API_KEY must contain only visible ASCII characters"
    );
    ensure!(
      !production || api_key.len() >= 32,
      "API_KEY must contain at least 32 characters in production"
    );
    let port = env.parse_or("SERVER_PORT", 3000)?;
    ensure!(port > 0, "SERVER_PORT cannot be zero");
    let schedule_expiry_ms = env.parse_or("SCHEDULE_EXPIRY_MS", file.schedule.cache_expiry_ms)?;
    ensure!(
      (1..=604_800_000).contains(&schedule_expiry_ms),
      "schedule.cache_expiry_ms (SCHEDULE_EXPIRY_MS) must be between 1 and 604800000"
    );

    let admin_session = file.admin.session.with_environment(&env)?;
    let cleanup_retry_interval = bounded_duration_or(
      &env,
      "ADMIN_SESSION_CLEANUP_RETRY_INTERVAL",
      "admin.session_cleanup_retry_interval",
      file.admin.session_cleanup_retry_interval,
    )?;
    file.quorum.validate()?;

    let admin_auth = AdminAuthConfig {
      username: env.required("ADMIN_USERNAME")?,
      password_hash: env.required("ADMIN_PASSWORD_HASH")?.into(),
    };

    ensure!(
      admin_auth.username.len() <= MAX_USERNAME_BYTES
        && admin_auth.username.trim() == admin_auth.username,
      "ADMIN_USERNAME must contain at most {MAX_USERNAME_BYTES} bytes without surrounding whitespace"
    );
    ensure!(
      parse_password_hash(&admin_auth.password_hash).is_some(),
      "ADMIN_PASSWORD_HASH must be an Argon2id v19 hash with a 16-byte or longer salt and digest, 19–64 MiB memory, 2–6 iterations and 1–4 lanes"
    );

    Ok(Self {
      production,
      security: SecurityConfig {
        api_key: api_key.into(),
      },
      database: DatabaseConfig::read(&env, production, file.database.pool)?,
      server: ServerConfig {
        host: env.parse_or("SERVER_HOST", IpAddr::from([127, 0, 0, 1]))?,
        port,
      },
      http: HttpConfig::read(&env, production, file.http)?,
      schedule_expiry_ms,
      admin: AdminConfig {
        auth: admin_auth,
        session: admin_session,
      },
      quorum: file.quorum,
      cleanup_retry_interval,
    })
  }
}

impl AdminSessionConfig {
  fn with_environment(self, env: &Environment<'_>) -> Result<Self> {
    let session = Self {
      idle_timeout: bounded_duration_or(
        env,
        "ADMIN_SESSION_IDLE_TIMEOUT",
        "admin.session.idle_timeout",
        self.idle_timeout,
      )?,
      max_lifetime: bounded_duration_or(
        env,
        "ADMIN_SESSION_MAX_LIFETIME",
        "admin.session.max_lifetime",
        self.max_lifetime,
      )?,
      retention: bounded_duration_or(
        env,
        "ADMIN_SESSION_RETENTION",
        "admin.session.retention",
        self.retention,
      )?,
      last_used_update_interval: bounded_duration_or(
        env,
        "ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL",
        "admin.session.last_used_update_interval",
        self.last_used_update_interval,
      )?,
      max_active_sessions: env.parse_or("ADMIN_MAX_ACTIVE_SESSIONS", self.max_active_sessions)?,
    };
    ensure!(
      (1..=1000).contains(&session.max_active_sessions),
      "admin.session.max_active_sessions (ADMIN_MAX_ACTIVE_SESSIONS) must be between 1 and 1000"
    );
    ensure!(
      session.idle_timeout <= session.max_lifetime,
      "admin.session.idle_timeout (ADMIN_SESSION_IDLE_TIMEOUT) cannot exceed max_lifetime (ADMIN_SESSION_MAX_LIFETIME)"
    );
    ensure!(
      session.last_used_update_interval < session.idle_timeout,
      "admin.session.last_used_update_interval (ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL) must be shorter than idle_timeout (ADMIN_SESSION_IDLE_TIMEOUT)"
    );
    Ok(session)
  }
}

#[cfg(test)]
mod tests;
