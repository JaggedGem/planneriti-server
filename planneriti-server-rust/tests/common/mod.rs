#![allow(dead_code)] // shared fixture; not every test binary uses every helper

use std::{
  num::NonZeroU32,
  sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
  },
};

use chrono::Duration;
use pgtemp::PgTempDB;
use planneriti_server_rust::{
  config::{
    AdminAuthConfig, AdminConfig, AdminSessionConfig, AdminSessionRateLimit, Config,
    DatabaseConfig, HttpConfig, PoolConfig, PostgresTls, RateLimit, RateLimitPolicy,
    SecurityConfig, ServerConfig,
  },
  db::Database,
  http::{AppState, ScheduleState},
  integrations::ceiti::CeitiClient,
  services::{
    admin::AdminAuthService,
    admin::credentials::hash_password,
    schedule::cache::ScheduleCache,
    schedule::{DateOverrideService, ScheduleService},
  },
};
use secrecy::SecretString;
use sqlx::{AssertSqlSafe, Executor};

static DATABASE_COUNTER: AtomicU32 = AtomicU32::new(0);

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
    tls: PostgresTls::Disable,
    root_cert: None,
    pool: PoolConfig {
      max_connections: 1,
      acquire_timeout_secs: 1,
      statement_timeout_secs: 1,
      ..Default::default()
    },
  }
}

/// Configuration for a disposable loopback PostgreSQL used by the tests.
/// The caller must hold the `PgTempDB` for the lifetime of the config.
pub fn postgres_config() -> DatabaseConfig {
  postgres_config_from_pg_placeholder()
}

fn postgres_config_from_pg_placeholder() -> DatabaseConfig {
  DatabaseConfig {
    host: "127.0.0.1".into(),
    port: 0,
    name: "planneriti_test".into(),
    user: "pgtemp".into(),
    password: "pgtemppw".into(),
    tls: PostgresTls::Disable,
    root_cert: None,
    pool: PoolConfig {
      max_connections: 1,
      acquire_timeout_secs: 1,
      statement_timeout_secs: 1,
      ..Default::default()
    },
  }
}

/// Every test gets its own database so that tests can run in parallel without
/// interfering with each other.
pub fn fresh_database_name() -> String {
  let id = DATABASE_COUNTER.fetch_add(1, Ordering::Relaxed);
  format!("planneriti_test_{}_{}", std::process::id(), id)
}

/// Creates a throwaway database (dropping a leftover one with the same name
/// first) so that every test starts from an empty schema.
pub async fn create_database(pg: &PgTempDB, config: &DatabaseConfig) {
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

/// Drops a throwaway database left behind by an individual test.
pub async fn drop_database(pg: &PgTempDB, config: &DatabaseConfig) {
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
  maintenance.close().await;
}

/// Connects to a fresh database and runs the migrations.
pub async fn connect_fresh(pg: &PgTempDB, mut config: DatabaseConfig) -> Database {
  config.name = fresh_database_name();
  create_database(pg, &config).await;

  let database = Database::connect(&config).await.unwrap();
  database.migrate().await.unwrap();
  database
}

pub fn config() -> Config {
  Config {
    production: false,
    security: SecurityConfig {
      api_key: "test-api-key-with-at-least-32-characters".into(),
    },
    database: postgres_config_from_pg_placeholder(),
    server: ServerConfig {
      host: "127.0.0.1".parse().unwrap(),
      port: 3000,
    },
    http: HttpConfig {
      allowed_hosts: vec![
        "testserver".into(),
        "localhost".into(),
        "[::1]".into(),
        "*.school.example".into(),
      ],
      frontend_origin: Some("https://app.example.com".parse().unwrap()),
      request_timeout_secs: 1,
      max_body_bytes: 1024,
      rate_limits: RateLimitPolicy {
        general: RateLimit {
          burst: NonZeroU32::try_from(60).unwrap(),
          replenish: Duration::seconds(1),
        },
        admin_auth: RateLimit {
          burst: NonZeroU32::try_from(5).unwrap(),
          replenish: Duration::seconds(12),
        },
        admin_session: AdminSessionRateLimit {
          ip: RateLimit {
            burst: NonZeroU32::new(30).unwrap(),
            replenish: Duration::seconds(2),
          },

          session_id: RateLimit {
            burst: NonZeroU32::new(15).unwrap(),
            replenish: Duration::seconds(4),
          },
        },
        expensive: RateLimit {
          burst: NonZeroU32::try_from(5).unwrap(),
          replenish: Duration::seconds(12),
        },
      },
    },
    schedule_expiry_ms: 5 * 60 * 1000,
    admin: AdminConfig {
      auth: AdminAuthConfig {
        username: "admin".into(),
        password_hash: "test-password-hash".into(),
      },
      session: AdminSessionConfig {
        idle_timeout: Duration::minutes(30),
        max_lifetime: Duration::hours(8),
        retention: Duration::days(30),
        last_used_update_interval: Duration::minutes(5),
        max_active_sessions: 3,
      },
    },
    cleanup_retry_interval: Duration::minutes(5),
  }
}

pub async fn state() -> (AppState, PgTempDB) {
  state_with(|_| {}).await
}

/// Builds the application state with the admin password hashed for real and
/// lets tests adjust the configuration before the services are constructed.
pub async fn state_with(mutate: impl FnMut(&mut Config)) -> (AppState, PgTempDB) {
  state_with_cache(mutate, ScheduleCache::new()).await
}

async fn state_with_cache(
  mut mutate: impl FnMut(&mut Config),
  schedule_cache: ScheduleCache,
) -> (AppState, PgTempDB) {
  let mut config = config();
  mutate(&mut config);

  let pg = PgTempDB::async_new().await;
  let db_config = postgres_config_from_pg(&pg, "postgres");
  config.database = db_config;
  config.database.name = fresh_database_name();

  create_database(&pg, &config.database).await;
  let database = Database::connect(&config.database).await.unwrap();
  database.migrate().await.unwrap();
  let schedule_service = Arc::new(ScheduleService::new(
    CeitiClient::new(),
    database.clone(),
    config.clone(),
    schedule_cache.clone(),
  ));
  let override_service = Arc::new(DateOverrideService::new(
    database.clone(),
    schedule_cache.clone(),
  ));
  let admin_auth_service = AdminAuthService::new(database.clone(), config.clone().admin);
  let state = AppState {
    config: Arc::new(config),
    database,
    schedule: ScheduleState {
      service: schedule_service,
      overrides: override_service,
    },
    admin: Arc::new(admin_auth_service),
  };

  (state, pg)
}

/// The same as `state`, but with a working Argon2id password hash so that the
/// admin login flow can be exercised end to end.
pub async fn admin_state(admin_password: &str) -> (AppState, PgTempDB) {
  admin_state_with(|_| {}, admin_password).await
}

/// The same as `admin_state`, with extra configuration adjustments.
pub async fn admin_state_with(
  mutate: impl FnMut(&mut Config),
  admin_password: &str,
) -> (AppState, PgTempDB) {
  admin_state_with_cache(mutate, admin_password, ScheduleCache::new()).await
}

pub async fn admin_state_with_cache(
  mut mutate: impl FnMut(&mut Config),
  admin_password: &str,
  schedule_cache: ScheduleCache,
) -> (AppState, PgTempDB) {
  state_with_cache(
    |config| {
      mutate(config);
      // Argon2id verification is deliberately expensive; the 1-second request
      // timeout used by other fixtures can otherwise make these tests flaky.
      config.http.request_timeout_secs = 15;
      let hash = hash_password(&SecretString::from(admin_password)).unwrap();
      config.admin.auth.password_hash = hash.into();
    },
    schedule_cache,
  )
  .await
}
