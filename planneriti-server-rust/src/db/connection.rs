use std::time::Duration;

use secrecy::ExposeSecret;
use sqlx::{
  ConnectOptions,
  postgres::{PgConnectOptions, PgPoolOptions, PgSslMode},
};

use crate::{
  config::{DatabaseConfig, PostgresTls},
  db::{Database, error::DatabaseResult},
};

impl Database {
  #[tracing::instrument(skip(config), name = "database_connect")]
  pub async fn connect(config: &DatabaseConfig) -> DatabaseResult<Self> {
    config
      .pool
      .validate()
      .map_err(|_| crate::db::DatabaseError::InvalidConfiguration)?;

    tracing::debug!(
      host = %config.host,
      port = config.port,
      database = %config.name,
      max_connections = config.pool.max_connections,
      min_connections = config.pool.min_connections,
      "Initializing database connection pool"
    );

    let pool_options = PgPoolOptions::new()
      .max_connections(config.pool.max_connections)
      .min_connections(config.pool.min_connections)
      .max_lifetime(Duration::from_secs(config.pool.max_lifetime_secs))
      .idle_timeout(Duration::from_secs(config.pool.idle_timeout_secs))
      .acquire_timeout(Duration::from_secs(config.pool.acquire_timeout_secs));

    let mut connect_options = PgConnectOptions::new()
      .host(&config.host)
      .port(config.port)
      .database(config.name.as_str())
      .username(config.user.expose_secret())
      .password(config.password.expose_secret())
      .ssl_mode(match config.tls {
        PostgresTls::VerifyFull => PgSslMode::VerifyFull,
        PostgresTls::Disable => PgSslMode::Disable,
      })
      .options([(
        "statement_timeout",
        format!("{}s", config.pool.statement_timeout_secs),
      )])
      .disable_statement_logging();
    if let Some(path) = &config.root_cert {
      connect_options = connect_options.ssl_root_cert(path);
    }

    let connection = pool_options.connect_with(connect_options).await?;

    Ok(Self(connection))
  }

  pub async fn close(&self) {
    tracing::debug!("Closing database connection pool");

    self.0.close().await;
  }
}
