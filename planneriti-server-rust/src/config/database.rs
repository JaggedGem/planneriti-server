use std::path::PathBuf;

use anyhow::{Result, bail};

use super::env;

pub enum DatabaseConfig {
  Sqlite {
    path: PathBuf,
    pool: PoolConfig,
  },
  Postgres {
    host: String,
    port: u16,
    name: String,
    user: String,
    password: String,
    pool: PoolConfig,
  },
}

pub struct PoolConfig {
  pub min_connections: u32,
  pub max_connections: u32,
  pub acquire_timeout_secs: u64,
  pub idle_timeout_secs: u64,
  pub max_lifetime_secs: u64,
}

impl PoolConfig {
  pub fn from_env() -> Result<Self> {
    Ok(Self {
      min_connections: env::parse("DB_MIN_CONNECTIONS")?,
      max_connections: env::parse("DB_MAX_CONNECTIONS")?,
      acquire_timeout_secs: env::parse("DB_ACQUIRE_TIMEOUT")?,
      idle_timeout_secs: env::parse("DB_IDLE_TIMEOUT")?,
      max_lifetime_secs: env::parse("DB_MAX_LIFETIME")?,
    })
  }
}

impl DatabaseConfig {
  pub fn from_env() -> Result<Self> {
    let engine = env::required("DB_ENGINE")?;

    match engine.to_ascii_lowercase().as_str() {
      "sqlite" => Ok(Self::Sqlite {
        path: PathBuf::from(env::required("SQLITE_PATH")?),
        pool: PoolConfig::from_env()?,
      }),

      "postgres" | "postgresql" => {
        let port: u16 = env::parse_or("DB_PORT", 5432)?;

        if port == 0 {
          bail!("DB_PORT cannot be zero");
        }

        Ok(Self::Postgres {
          host: env::required("DB_HOST")?,
          port,
          name: env::required("DB_NAME")?,
          user: env::required("DB_USER")?,
          password: env::required("DB_PASSWORD")?,
          pool: PoolConfig::from_env()?,
        })
      }

      _ => bail!("Unsupported DB_ENGINE: {engine}. Expected sqlite or postgres"),
    }
  }
}
