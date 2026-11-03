use std::sync::Arc;

use planneriti_server_rust::{
  config::{Config, DatabaseConfig, HttpConfig, PoolConfig, SecurityConfig, ServerConfig},
  db::Database,
  http::AppState,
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
  }
}

pub async fn state() -> AppState {
  let config = config();
  let database = Database::connect(&config.database, true).await.unwrap();
  AppState {
    config: Arc::new(config),
    database,
  }
}
