mod database;
mod env;
mod http;

use anyhow::{Result, bail, ensure};
use chrono::Duration;
use dotenvy::{dotenv, from_path};
use duration_str::parse_chrono;
use env::Environment;
use secrecy::SecretString;
use std::{io::ErrorKind, net::IpAddr, path::Path};

pub use database::{DatabaseConfig, PoolConfig, PostgresTls};
pub use http::HttpConfig;
pub(crate) use http::authority_host;

#[derive(Debug, Clone)]
pub struct Config {
  pub database: DatabaseConfig,
  pub security: SecurityConfig,
  pub server: ServerConfig,
  pub http: HttpConfig,
  pub admin: AdminConfig,
  pub production: bool,
  pub schedule_expiry_ms: u64,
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

#[derive(Clone, Debug)]
pub struct AdminSessionConfig {
  pub idle_timeout: Duration,
  pub max_lifetime: Duration,
  pub retention: Duration,
  pub last_used_update_interval: Duration,
  pub max_active_sessions: i64,
}

impl Config {
  /// Load dotenv before starting any threads; use `from_env` for read-only access.
  pub fn load(path: Option<&Path>) -> Result<Self> {
    match path {
      Some(path) => {
        from_path(path).map_err(|_| anyhow::anyhow!("Failed to load environment file"))?;
      }
      None => match dotenv() {
        Ok(_) => {}
        Err(dotenvy::Error::Io(err)) if err.kind() == ErrorKind::NotFound => {}
        Err(_) => bail!("Failed to load environment file"),
      },
    }
    Self::from_env()
  }

  pub fn from_env() -> Result<Self> {
    Self::from_source(env::system)
  }

  fn from_source(read: impl Fn(&str) -> Result<Option<String>>) -> Result<Self> {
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
    let schedule_expiry_ms = env.parse_or("SCHEDULE_EXPIRY_MS", 5 * 60 * 1000)?;
    ensure!(
      (1..=604_800_000).contains(&schedule_expiry_ms),
      "SCHEDULE_EXPIRY_MS must be between 1 and 604800000"
    );

    let admin_session = AdminSessionConfig {
      idle_timeout: required_duration(&env, "ADMIN_SESSION_IDLE_TIMEOUT")?,
      max_lifetime: required_duration(&env, "ADMIN_SESSION_MAX_LIFETIME")?,
      retention: required_duration(&env, "ADMIN_SESSION_RETENTION")?,
      last_used_update_interval: required_duration(
        &env,
        "ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL",
      )?,
      max_active_sessions: env.parse_or("ADMIN_MAX_ACTIVE_SESSIONS", 3)?,
    };
    ensure!(
      admin_session.idle_timeout > Duration::zero(),
      "ADMIN_SESSION_IDLE_TIMEOUT must be positive"
    );
    ensure!(
      admin_session.max_lifetime > Duration::zero(),
      "ADMIN_SESSION_MAX_LIFETIME must be positive"
    );
    ensure!(
      admin_session.retention > Duration::zero(),
      "ADMIN_SESSION_RETENTION must be positive"
    );
    ensure!(
      admin_session.last_used_update_interval > Duration::zero(),
      "ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL must be positive"
    );
    ensure!(
      admin_session.idle_timeout <= admin_session.max_lifetime,
      "ADMIN_SESSION_IDLE_TIMEOUT cannot exceed ADMIN_SESSION_MAX_LIFETIME"
    );
    ensure!(
      admin_session.last_used_update_interval <= admin_session.idle_timeout,
      "ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL cannot exceed ADMIN_SESSION_IDLE_TIMEOUT"
    );

    let admin_auth = AdminAuthConfig {
      username: env.required("ADMIN_USERNAME")?,
      password_hash: env.required("ADMIN_PASSWORD_HASH")?.into(),
    };

    Ok(Self {
      production,
      security: SecurityConfig {
        api_key: api_key.into(),
      },
      database: DatabaseConfig::read(&env, production)?,
      server: ServerConfig {
        host: env.parse_or("SERVER_HOST", IpAddr::from([127, 0, 0, 1]))?,
        port,
      },
      http: HttpConfig::read(&env, production)?,
      schedule_expiry_ms,
      admin: AdminConfig {
        auth: admin_auth,
        session: admin_session,
      },
    })
  }
}

/// Reads a required variable and parses it as a human-readable duration such as
/// `30m`, `8h` or `30d`. The offending value is never echoed in the error.
fn required_duration(env: &Environment<'_>, name: &str) -> Result<Duration> {
  let value = env.required(name)?;

  parse_chrono(&value)
    .map_err(|_| anyhow::anyhow!("Invalid {name}: expected a duration such as 30m, 8h or 30d"))
}

#[cfg(test)]
mod tests;
