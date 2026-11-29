use std::sync::Arc;

use chrono::Duration;
use planneriti_server_rust::{
  config::{
    AdminAuthConfig, AdminConfig, AdminSessionConfig, Config, DatabaseConfig, HttpConfig,
    PoolConfig, SecurityConfig, ServerConfig,
  },
  db::Database,
  http::AppState,
  integrations::ceiti::CeitiClient,
  services::{admin::AdminAuthService, schedule::ScheduleService},
};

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
      allowed_origins: vec!["https://app.example.com".parse().unwrap()],
      request_timeout_secs: 1,
      max_body_bytes: 1024,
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
  let config = config();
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
