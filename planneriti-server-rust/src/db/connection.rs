use std::time::Duration;

use sqlx::{
  ConnectOptions,
  postgres::{PgConnectOptions, PgPoolOptions, PgSslMode},
  sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};

use crate::{
  config::{DatabaseConfig, PostgresTls},
  db::{Database, error::DatabaseResult},
};

impl Database {
  #[tracing::instrument(skip(config), name = "database_connect")]
  pub async fn connect(config: &DatabaseConfig, create_db: bool) -> DatabaseResult<Self> {
    config
      .pool()
      .validate()
      .map_err(|_| crate::db::DatabaseError::InvalidConfiguration)?;
    match config {
      DatabaseConfig::Sqlite {
        path,
        pool: pool_config,
      } => {
        tracing::debug!(
          engine = "sqlite",
          path = %path.display(),
          max_connections = pool_config.max_connections,
          min_connections = pool_config.min_connections,
          "Initializing database connection pool"
        );

        let pool_options = SqlitePoolOptions::new()
          .max_connections(pool_config.max_connections)
          .min_connections(pool_config.min_connections)
          .max_lifetime(Duration::from_secs(pool_config.max_lifetime_secs))
          .idle_timeout(Duration::from_secs(pool_config.idle_timeout_secs))
          .acquire_timeout(Duration::from_secs(pool_config.acquire_timeout_secs));

        let connect_options = SqliteConnectOptions::new()
          .filename(path)
          .create_if_missing(create_db)
          .foreign_keys(true)
          .busy_timeout(Duration::from_secs(pool_config.statement_timeout_secs))
          .disable_statement_logging();

        let connection = pool_options.connect_with(connect_options).await?;

        Ok(Self::SQLite(connection))
      }

      DatabaseConfig::Postgres {
        host,
        port,
        name,
        user,
        password,
        tls,
        root_cert,
        pool: pool_config,
      } => {
        tracing::debug!(
          engine = "postgres",
          host = %host,
          port = *port,
          database = %name,
          max_connections = pool_config.max_connections,
          min_connections = pool_config.min_connections,
          "Initializing database connection pool"
        );

        let pool_options = PgPoolOptions::new()
          .max_connections(pool_config.max_connections)
          .min_connections(pool_config.min_connections)
          .max_lifetime(Duration::from_secs(pool_config.max_lifetime_secs))
          .idle_timeout(Duration::from_secs(pool_config.idle_timeout_secs))
          .acquire_timeout(Duration::from_secs(pool_config.acquire_timeout_secs));

        let mut connect_options = PgConnectOptions::new()
          .host(host)
          .port(*port)
          .database(name.as_str())
          .username(user.as_str())
          .password(password)
          .ssl_mode(match tls {
            PostgresTls::VerifyFull => PgSslMode::VerifyFull,
            PostgresTls::Disable => PgSslMode::Disable,
          })
          // todo: implement some kind of statement timeout for postgres
          // .options([(
          //   "statement_timeout",
          //   format!("{}s", pool_config.statement_timeout_secs),
          // )])
          .disable_statement_logging();
        if let Some(path) = root_cert {
          connect_options = connect_options.ssl_root_cert(path);
        }

        let connection = pool_options.connect_with(connect_options).await?;

        Ok(Self::Postgres(connection))
      }
    }
  }

  pub async fn close(&self) {
    tracing::debug!("Closing database connection pool");

    match self {
      Self::Postgres(pool) => pool.close().await,
      Self::SQLite(pool) => pool.close().await,
    }
  }
}
