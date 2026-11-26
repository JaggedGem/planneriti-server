use std::path::PathBuf;

use anyhow::{Result, bail, ensure};

use super::env::Environment;

use secrecy::SecretString;

#[derive(Debug, Clone)]
pub enum DatabaseConfig {
  Sqlite {
    path: PathBuf,
    pool: PoolConfig,
  },
  Postgres {
    host: String,
    port: u16,
    name: String,
    user: SecretString,
    password: SecretString,
    tls: PostgresTls,
    root_cert: Option<PathBuf>,
    pool: PoolConfig,
  },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostgresTls {
  VerifyFull,
  Disable,
}

#[derive(Clone, Debug)]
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
    Self {
      min_connections: 0,
      max_connections: 5,
      acquire_timeout_secs: 5,
      idle_timeout_secs: 300,
      max_lifetime_secs: 1800,
      statement_timeout_secs: 10,
    }
  }
}

impl PoolConfig {
  pub fn validate(&self) -> Result<()> {
    ensure!(
      (1..=1000).contains(&self.max_connections),
      "DB_MAX_CONNECTIONS must be between 1 and 1000"
    );
    ensure!(
      self.min_connections <= self.max_connections,
      "DB_MIN_CONNECTIONS exceeds DB_MAX_CONNECTIONS"
    );
    ensure!(
      (1..=300).contains(&self.acquire_timeout_secs),
      "DB_ACQUIRE_TIMEOUT must be between 1 and 300 seconds"
    );
    ensure!(
      (1..=86400).contains(&self.idle_timeout_secs),
      "DB_IDLE_TIMEOUT must be between 1 and 86400 seconds"
    );
    ensure!(
      (1..=604800).contains(&self.max_lifetime_secs),
      "DB_MAX_LIFETIME must be between 1 and 604800 seconds"
    );
    ensure!(
      (1..=300).contains(&self.statement_timeout_secs),
      "DB_STATEMENT_TIMEOUT must be between 1 and 300 seconds"
    );
    Ok(())
  }

  fn read(env: &Environment<'_>) -> Result<Self> {
    let defaults = Self::default();
    let pool = Self {
      min_connections: env.parse_or("DB_MIN_CONNECTIONS", defaults.min_connections)?,
      max_connections: env.parse_or("DB_MAX_CONNECTIONS", defaults.max_connections)?,
      acquire_timeout_secs: env.parse_or("DB_ACQUIRE_TIMEOUT", defaults.acquire_timeout_secs)?,
      idle_timeout_secs: env.parse_or("DB_IDLE_TIMEOUT", defaults.idle_timeout_secs)?,
      max_lifetime_secs: env.parse_or("DB_MAX_LIFETIME", defaults.max_lifetime_secs)?,
      statement_timeout_secs: env
        .parse_or("DB_STATEMENT_TIMEOUT", defaults.statement_timeout_secs)?,
    };
    pool.validate()?;
    Ok(pool)
  }
}

impl DatabaseConfig {
  pub fn pool(&self) -> &PoolConfig {
    match self {
      Self::Sqlite { pool, .. } | Self::Postgres { pool, .. } => pool,
    }
  }

  pub(super) fn read(env: &Environment<'_>, production: bool) -> Result<Self> {
    let engine = env.required("DB_ENGINE")?;
    let pool = PoolConfig::read(env)?;
    match engine.trim().to_ascii_lowercase().as_str() {
      "sqlite" => {
        let path = PathBuf::from(env.required("SQLITE_PATH")?.trim());
        ensure!(
          path.as_os_str() != ":memory:" || pool.max_connections == 1,
          "In-memory SQLite requires DB_MAX_CONNECTIONS=1"
        );
        Ok(Self::Sqlite { path, pool })
      }
      "postgres" | "postgresql" => {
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
          std::fs::File::open(path).map_err(|_| {
            anyhow::anyhow!("DB_SSL_ROOT_CERT must name a readable certificate file")
          })?;
        }
        Ok(Self::Postgres {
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
      _ => bail!("DB_ENGINE must be sqlite or postgres"),
    }
  }
}
