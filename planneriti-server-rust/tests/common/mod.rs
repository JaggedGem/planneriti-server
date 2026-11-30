#![allow(dead_code)] // shared fixture; not every test binary uses every helper

use std::{num::NonZeroU32, sync::Arc};

use chrono::Duration;
use planneriti_server_rust::{
  config::{
    AdminAuthConfig, AdminConfig, AdminSessionConfig, AdminSessionRateLimit, Config,
    DatabaseConfig, HttpConfig, PoolConfig, RateLimit, RateLimitPolicy, SecurityConfig,
    ServerConfig,
  },
  db::Database,
  http::AppState,
  integrations::ceiti::CeitiClient,
  services::{
    admin::AdminAuthService, admin::credentials::hash_password, schedule::ScheduleService,
  },
};
use secrecy::SecretString;

pub fn config() -> Config {
  Config {
    production: false,
    security: SecurityConfig {
      api_key: "test-api-key-with-at-least-32-characters".into(),
    },
    database: DatabaseConfig::Sqlite {
      path: ":memory:".into(),
      pool: PoolConfig {
        max_connections: 1,
        ..Default::default()
      },
    },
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
  }
}

pub async fn state() -> AppState {
  state_with(|_| {}).await
}

/// Builds the application state with the admin password hashed for real and
/// lets tests adjust the configuration before the services are constructed.
pub async fn state_with(mut mutate: impl FnMut(&mut Config)) -> AppState {
  let mut config = config();
  mutate(&mut config);

  let database = Database::connect(&config.database, true).await.unwrap();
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
