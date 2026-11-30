#![allow(dead_code)] // shared fixture; not every test binary uses every helper

use std::{
  fs,
  io::Write,
  mem,
  num::NonZeroU32,
  process::Command,
  sync::{
    Arc, Once,
    atomic::{AtomicU32, Ordering},
  },
  time::{Duration as StdDuration, Instant},
};

use chrono::Duration;
use planneriti_server_rust::{
  config::{
    AdminAuthConfig, AdminConfig, AdminSessionConfig, AdminSessionRateLimit, Config,
    DatabaseConfig, HttpConfig, PoolConfig, PostgresTls, RateLimit, RateLimitPolicy,
    SecurityConfig, ServerConfig,
  },
  db::Database,
  http::AppState,
  integrations::ceiti::CeitiClient,
  services::{
    admin::AdminAuthService, admin::credentials::hash_password, schedule::ScheduleService,
  },
};
use secrecy::SecretString;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgSslMode};
use sqlx::{AssertSqlSafe, Executor};

const TEST_POSTGRES_PORT_DEFAULT: u16 = 55432;

static DATABASE_COUNTER: AtomicU32 = AtomicU32::new(0);
static SERVER_STARTED: Once = Once::new();

fn test_postgres_port() -> u16 {
  std::env::var("TEST_POSTGRES_PORT")
    .ok()
    .and_then(|value| value.parse().ok())
    .unwrap_or(TEST_POSTGRES_PORT_DEFAULT)
}

/// Ensures a disposable loopback PostgreSQL is reachable on the configured test
/// port, starting one (via initdb/pg_ctl with trust authentication) if none is
/// already running. The server is left running after the tests finish.
pub async fn ensure_postgres() {
  let port = test_postgres_port();

  SERVER_STARTED.call_once(|| {
    let _ = start_server(port);
  });

  wait_until_connectable(port).await;
  ensure_test_role(port).await;
}

fn pg_connect_options(port: u16, database: &str, user: &str) -> PgConnectOptions {
  PgConnectOptions::new()
    .host("127.0.0.1")
    .port(port)
    .database(database)
    .username(user)
    .ssl_mode(PgSslMode::Disable)
}

async fn can_connect(port: u16) -> bool {
  match PgPoolOptions::new()
    .max_connections(1)
    .connect_with(pg_connect_options(port, "postgres", "postgres"))
    .await
  {
    Ok(pool) => {
      pool.close().await;
      true
    }
    Err(_) => false,
  }
}

async fn wait_until_connectable(port: u16) {
  let deadline = Instant::now() + StdDuration::from_secs(30);
  loop {
    if can_connect(port).await {
      return;
    }
    if Instant::now() >= deadline {
      panic!("test PostgreSQL on port {port} did not become ready");
    }
    tokio::time::sleep(StdDuration::from_millis(200)).await;
  }
}

fn start_server(port: u16) -> std::io::Result<()> {
  let temp = tempfile::tempdir()?;
  let data_dir = temp.path().to_path_buf();
  mem::forget(temp); // keep the data directory for the lifetime of the process

  let status = Command::new("initdb")
    .args([
      "--auth=trust",
      "--auth-local=trust",
      "--username=postgres",
      "-D",
      data_dir.to_str().unwrap(),
    ])
    .status()?;
  if !status.success() {
    return Err(std::io::Error::other("initdb failed"));
  }

  let conf = data_dir.join("postgresql.conf");
  fs::OpenOptions::new().append(true).open(&conf)?.write_all(
    format!(
      "port = {}\nlisten_addresses = '127.0.0.1'\nunix_socket_directories = '/tmp'\n",
      port
    )
    .as_bytes(),
  )?;

  let logfile = data_dir.join("postgres.log");
  let status = Command::new("pg_ctl")
    .args([
      "-D",
      data_dir.to_str().unwrap(),
      "-l",
      logfile.to_str().unwrap(),
      "start",
    ])
    .status()?;
  if !status.success() {
    // Another test binary already started a server on this port; that is fine.
    return Ok(());
  }
  Ok(())
}

async fn ensure_test_role(port: u16) {
  let options = pg_connect_options(port, "postgres", "postgres");
  let pool = match PgPoolOptions::new()
    .max_connections(1)
    .connect_with(options)
    .await
  {
    Ok(pool) => pool,
    Err(error) => panic!("could not connect to test PostgreSQL maintenance database: {error}"),
  };
  let result = sqlx::query("CREATE ROLE \"planneriti_test\" SUPERUSER LOGIN;")
    .execute(&pool)
    .await;
  pool.close().await;
  if let Err(error) = result {
    let already_exists = error
      .as_database_error()
      .and_then(|database_error| database_error.code())
      .as_deref()
      == Some("42710");
    if !already_exists {
      panic!("could not create test PostgreSQL role: {error}");
    }
  }
}

/// Configuration for the disposable loopback PostgreSQL used by the tests.
/// See docs/production-hardening.md for how to start it.
pub fn postgres_config() -> DatabaseConfig {
  let port = test_postgres_port();

  DatabaseConfig {
    host: "127.0.0.1".into(),
    port,
    name: "planneriti_test".into(),
    user: "planneriti_test".into(),
    password: "disposable-test-password".into(),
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
pub async fn create_database(config: &DatabaseConfig) {
  ensure_postgres().await;
  let mut maintenance = config.clone();
  maintenance.name = "postgres".into();
  // Maintenance DDL runs against a shared, loaded disposable server; it must
  // not be subject to the 1s statement deadline the pool config enforces.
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
pub async fn drop_database(config: &DatabaseConfig) {
  ensure_postgres().await;
  let mut maintenance = config.clone();
  maintenance.name = "postgres".into();
  // Maintenance DDL runs against a shared, loaded disposable server; it must
  // not be subject to the 1s statement deadline the pool config enforces.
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
pub async fn connect_fresh(mut config: DatabaseConfig) -> Database {
  config.name = fresh_database_name();
  create_database(&config).await;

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
    database: postgres_config(),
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

pub async fn state() -> AppState {
  state_with(|_| {}).await
}

/// Builds the application state with the admin password hashed for real and
/// lets tests adjust the configuration before the services are constructed.
pub async fn state_with(mut mutate: impl FnMut(&mut Config)) -> AppState {
  let mut config = config();
  config.database.name = fresh_database_name();
  mutate(&mut config);

  create_database(&config.database).await;
  let database = Database::connect(&config.database).await.unwrap();
  database.migrate().await.unwrap();
  let schedule_service = Arc::new(ScheduleService::new(
    CeitiClient::new(),
    database.clone(),
    config.clone(),
  ));
  let admin_auth_service = AdminAuthService::new(database.clone(), config.clone().admin);
  AppState {
    config: Arc::new(config),
    database,
    schedule: schedule_service,
    admin: Arc::new(admin_auth_service),
  }
}

/// The same as `state`, but with a working Argon2id password hash so that the
/// admin login flow can be exercised end to end.
pub async fn admin_state(admin_password: &str) -> AppState {
  admin_state_with(|_| {}, admin_password).await
}

/// The same as `admin_state`, with extra configuration adjustments.
pub async fn admin_state_with(
  mut mutate: impl FnMut(&mut Config),
  admin_password: &str,
) -> AppState {
  state_with(|config| {
    mutate(config);
    // Argon2id verification is deliberately expensive; the 1-second request
    // timeout used by other fixtures can otherwise make these tests flaky.
    config.http.request_timeout_secs = 15;
    let hash = hash_password(&SecretString::from(admin_password)).unwrap();
    config.admin.auth.password_hash = hash.into();
  })
  .await
}
