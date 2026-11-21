mod database;
mod env;
mod http;

use std::{io::ErrorKind, net::IpAddr, path::Path};

use anyhow::{Result, bail, ensure};
use dotenvy::{dotenv, from_path};

pub use database::{DatabaseConfig, PoolConfig, PostgresTls};
use env::Environment;
pub use http::HttpConfig;
pub(crate) use http::authority_host;

// Deliberately no Debug implementation: Config contains credentials.
#[derive(Clone)]
pub struct Config {
  pub database: DatabaseConfig,
  pub security: SecurityConfig,
  pub server: ServerConfig,
  pub http: HttpConfig,
  pub production: bool,
  pub schedule_expiry_ms: u64,
}

#[derive(Clone)]
pub struct SecurityConfig {
  pub api_key: String,
}

#[derive(Clone)]
pub struct ServerConfig {
  pub host: IpAddr,
  pub port: u16,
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
    Ok(Self {
      production,
      security: SecurityConfig { api_key },
      database: DatabaseConfig::read(&env, production)?,
      server: ServerConfig {
        host: env.parse_or("SERVER_HOST", IpAddr::from([127, 0, 0, 1]))?,
        port,
      },
      http: HttpConfig::read(&env, production)?,
      schedule_expiry_ms,
    })
  }
}

#[cfg(test)]
mod tests;
