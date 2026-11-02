mod database;
mod env;

use std::{io::ErrorKind, net::IpAddr, path::Path};

use anyhow::{Context, Result};
use dotenvy::{dotenv, from_path};

pub use database::DatabaseConfig;

pub struct Config {
  pub admin: AdminConfig,
  pub database: DatabaseConfig,
  pub email: EmailConfig,
  pub security: SecurityConfig,
  pub debug: bool,
  pub server: ServerConfig,
}

pub struct AdminConfig {
  pub username: String,
  pub password: String,
}

pub struct EmailConfig {
  pub from_address: String,
  pub sendgrid_api_key: String,
}

pub struct SecurityConfig {
  pub api_key: String,
  pub jwt_algorithm: String,
  pub pepper_secret: String,
  pub secret_key: String,
}

pub struct ServerConfig {
  pub host: IpAddr,
  pub port: u16,
}

impl Config {
  pub fn load(path: Option<&Path>) -> Result<Self> {
    match path {
      Some(path) => {
        from_path(path).with_context(|| format!("Failed to load {}", path.display()))?;
      }

      None => match dotenv() {
        Ok(_) => {}
        Err(dotenvy::Error::Io(err)) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
      },
    }

    Self::from_env()
  }

  pub fn from_env() -> Result<Self> {
    Ok(Self {
      admin: AdminConfig {
        username: env::required("ADMIN_USERNAME")?,
        password: env::required("ADMIN_PASSWORD")?,
      },

      database: DatabaseConfig::from_env()?,

      email: EmailConfig {
        from_address: env::required("FROM_EMAIL")?,
        sendgrid_api_key: env::required("SENDGRID_API_KEY")?,
      },

      security: SecurityConfig {
        api_key: env::required("API_KEY")?,
        jwt_algorithm: env::required("JWT_ALGORITHM")?,
        pepper_secret: env::required("PEPPER_SECRET")?,
        secret_key: env::required("SECRET_KEY")?,
      },

      server: ServerConfig {
        host: env::parse("SERVER_HOST")?,
        port: env::parse("SERVER_PORT")?,
      },

      debug: env::parse_bool_or("DEBUG", false)?,
    })
  }
}
