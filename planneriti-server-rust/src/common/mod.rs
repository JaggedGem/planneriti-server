mod cache;
pub mod serde;

#[cfg(test)]
use pgtemp::PgTempDB;
#[cfg(test)]
use planneriti_server_rust::{config::DatabaseConfig, db::Database};
#[cfg(test)]
#[cfg(test)]
use sqlx::{AssertSqlSafe, Executor};

#[cfg(test)]
/// Builds a `DatabaseConfig` from a running `PgTempDB` instance, using the
/// given database name.
pub fn postgres_config_from_pg(pg: &PgTempDB, dbname: &str) -> DatabaseConfig {
  let uri = pg.connection_uri();
  let rest = uri.strip_prefix("postgresql://").unwrap();
  let (auth, host_db) = rest.split_once('@').unwrap();
  let (user, pass) = auth.split_once(':').unwrap();
  let (host_port, _db) = host_db.split_once('/').unwrap();
  let (host, port) = host_port.split_once(':').unwrap();

  DatabaseConfig {
    host: host.to_string(),
    port: port.parse().unwrap(),
    name: dbname.to_string(),
    user: user.to_string().into(),
    password: pass.to_string().into(),
    tls: crate::config::PostgresTls::Disable,
    root_cert: None,
    pool: crate::config::PoolConfig {
      max_connections: 1,
      acquire_timeout_secs: 1,
      statement_timeout_secs: 1,
      ..Default::default()
    },
  }
}

#[cfg(test)]
/// Creates a throwaway database (dropping a leftover one with the same name
/// first) so that every test starts from an empty schema.
pub async fn create_database_from_pg(pg: &PgTempDB, config: &DatabaseConfig) {
  let mut maintenance = postgres_config_from_pg(pg, "postgres");
  maintenance.pool.statement_timeout_secs = 30;

  let maintenance = Database::connect(&maintenance).await.unwrap();
  maintenance
    .0
    .execute(AssertSqlSafe(format!(
      "DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)",
      config.name
    )))
    .await
    .unwrap();
  maintenance
    .0
    .execute(AssertSqlSafe(format!(
      "CREATE DATABASE \"{}\"",
      config.name
    )))
    .await
    .unwrap();
  maintenance.close().await;
}

#[cfg(test)]
/// Connects to a fresh database and runs the migrations.
pub async fn connect_fresh(pg: &PgTempDB, config: DatabaseConfig) -> Database {
  create_database_from_pg(pg, &config).await;

  let database = Database::connect(&config).await.unwrap();
  database.migrate().await.unwrap();
  database
}

pub use cache::error::{CacheError, CacheResult};
pub use cache::etag::generate_etag;

pub struct PaginatedResult<T> {
  pub items: Vec<T>,
  pub total: u64,
  pub page: u32,
  pub per_page: u32,
}
