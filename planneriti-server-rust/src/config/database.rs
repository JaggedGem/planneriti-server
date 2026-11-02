use std::path::PathBuf;

use anyhow::{Result, bail};

use super::env;

pub enum DatabaseConfig {
  Sqlite {
    path: PathBuf,
  },
  Postgres {
    host: String,
    port: u16,
    name: String,
    user: String,
    password: String,
  },
}

impl DatabaseConfig {
  pub fn from_env() -> Result<Self> {
    let engine = env::required("DB_ENGINE")?;

    match engine.to_ascii_lowercase().as_str() {
      "sqlite" => Ok(Self::Sqlite {
        path: PathBuf::from(env::required("SQLITE_PATH")?),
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
        })
      }

      _ => bail!("Unsupported DB_ENGINE: {engine}. Expected sqlite or postgres"),
    }
  }
}
