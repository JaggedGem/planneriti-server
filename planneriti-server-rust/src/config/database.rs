use std::path::PathBuf;

use anyhow::{Result, bail, ensure};

use super::{env::Environment, file::FileConfig};

use secrecy::SecretString;
use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct DatabaseConfig {
  pub host: String,
  pub port: u16,
  pub name: String,
  pub user: SecretString,
  pub password: SecretString,
  pub tls: PostgresTls,
  pub root_cert: Option<PathBuf>,
  pub pool: PoolConfig,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostgresTls {
  VerifyFull,
  Disable,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolConfig {
  pub min_connections: u32,
  pub max_connections: u32,
  pub acquire_timeout_secs: u64,
  pub idle_timeout_secs: u64,
  pub max_lifetime_secs: u64,
  pub statement_timeout_secs: u64,
}

impl Default for PoolConfig {
  fn default() -> Self {
    FileConfig::defaults().database.pool
  }
}

impl PoolConfig {
  pub fn validate(&self) -> Result<()> {
    ensure!(
      (1..=1000).contains(&self.max_connections),
      "database.pool.max_connections (DB_MAX_CONNECTIONS) must be between 1 and 1000"
    );
    ensure!(
      self.min_connections <= self.max_connections,
      "database.pool.min_connections (DB_MIN_CONNECTIONS) exceeds max_connections (DB_MAX_CONNECTIONS)"
    );
    ensure!(
      (1..=300).contains(&self.acquire_timeout_secs),
      "database.pool.acquire_timeout_secs (DB_ACQUIRE_TIMEOUT) must be between 1 and 300 seconds"
    );
    ensure!(
      (1..=86400).contains(&self.idle_timeout_secs),
      "database.pool.idle_timeout_secs (DB_IDLE_TIMEOUT) must be between 1 and 86400 seconds"
    );
    ensure!(
      (1..=604800).contains(&self.max_lifetime_secs),
      "database.pool.max_lifetime_secs (DB_MAX_LIFETIME) must be between 1 and 604800 seconds"
    );
    ensure!(
      (1..=300).contains(&self.statement_timeout_secs),
      "database.pool.statement_timeout_secs (DB_STATEMENT_TIMEOUT) must be between 1 and 300 seconds"
    );
    Ok(())
  }

  fn with_environment(self, env: &Environment<'_>) -> Result<Self> {
    let pool = Self {
      min_connections: env.parse_or("DB_MIN_CONNECTIONS", self.min_connections)?,
      max_connections: env.parse_or("DB_MAX_CONNECTIONS", self.max_connections)?,
      acquire_timeout_secs: env.parse_or("DB_ACQUIRE_TIMEOUT", self.acquire_timeout_secs)?,
      idle_timeout_secs: env.parse_or("DB_IDLE_TIMEOUT", self.idle_timeout_secs)?,
      max_lifetime_secs: env.parse_or("DB_MAX_LIFETIME", self.max_lifetime_secs)?,
      statement_timeout_secs: env.parse_or("DB_STATEMENT_TIMEOUT", self.statement_timeout_secs)?,
    };
    pool.validate()?;
    Ok(pool)
  }
}

impl DatabaseConfig {
  pub(super) fn read(env: &Environment<'_>, production: bool, pool: PoolConfig) -> Result<Self> {
    let pool = pool.with_environment(env)?;
    let port = env.parse_or("DB_PORT", 5432)?;
    ensure!(port > 0, "DB_PORT cannot be zero");
    let tls = match env
      .optional("DB_SSL_MODE")?
      .as_deref()
      .unwrap_or("verify-full")
    {
      "verify-full" => PostgresTls::VerifyFull,
      "disable" if !production => PostgresTls::Disable,
      _ => bail!("DB_SSL_MODE must be verify-full (disable is permitted only in development)"),
    };
    let root_cert = env.optional("DB_SSL_ROOT_CERT")?.map(PathBuf::from);
    if let Some(path) = &root_cert {
      ensure!(
        path.is_file(),
        "DB_SSL_ROOT_CERT must name a readable certificate file"
      );
      std::fs::File::open(path)
        .map_err(|_| anyhow::anyhow!("DB_SSL_ROOT_CERT must name a readable certificate file"))?;
    }
    Ok(Self {
      host: env.required("DB_HOST")?,
      port,
      name: env.required("DB_NAME")?,
      user: env.required("DB_USER")?.into(),
      password: env.required("DB_PASSWORD")?.into(),
      tls,
      root_cert,
      pool,
    })
  }
}
