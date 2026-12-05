mod common;

use chrono::Duration;
use pgtemp::PgTempDB;
use planneriti_server_rust::{
  config::{AdminAuthConfig, AdminConfig, AdminSessionConfig},
  db::Database,
  domain::admin::credentials::AdminCredentials,
  services::admin::{AdminAuthService, credentials::hash_password},
};
use secrecy::{ExposeSecret, SecretString};

const USERNAME: &str = "admin";
const PASSWORD: &str = "correct horse battery staple";

fn admin_config(password_hash: &str) -> AdminConfig {
  AdminConfig {
    auth: AdminAuthConfig {
      username: USERNAME.to_owned(),
      password_hash: password_hash.into(),
    },
    session: AdminSessionConfig {
      idle_timeout: Duration::minutes(30),
      max_lifetime: Duration::hours(8),
      retention: Duration::days(30),
      last_used_update_interval: Duration::minutes(5),
      max_active_sessions: 3,
    },
  }
}

fn credentials(password: &str) -> AdminCredentials {
  AdminCredentials {
    username: USERNAME.to_owned(),
    password: SecretString::from(password),
  }
}

async fn setup() -> (Database, AdminAuthService, PgTempDB) {
  let pg = PgTempDB::async_new().await;
  let config = common::postgres_config_from_pg(&pg, "planneriti_test");
  let database = common::connect_fresh(&pg, config).await;

  let password_hash = hash_password(&SecretString::from(PASSWORD)).unwrap();
  let service = AdminAuthService::new(database.clone(), admin_config(&password_hash));

  (database, service, pg)
}

#[tokio::test]
async fn login_returns_a_token_that_authenticates() {
  let (database, service, _pg) = setup().await;

  let login = service.login(credentials(PASSWORD)).await.unwrap();

  let session = service.authenticate(&login.token).await.unwrap();
  assert_eq!(session.id, login.session.id);
  assert_eq!(session.username, USERNAME);

  let other = AdminAuthService::new(
    database.clone(),
    admin_config(&hash_password(&SecretString::from(PASSWORD)).unwrap()),
  );
  assert!(other.authenticate(&login.token).await.is_ok());
  database.close().await;
}

#[tokio::test]
async fn login_rejects_invalid_credentials() {
  let (database, service, _pg) = setup().await;

  assert!(service.login(credentials("wrong password")).await.is_err());

  let unknown_user = AdminCredentials {
    username: "root".to_owned(),
    password: SecretString::from(PASSWORD),
  };
  assert!(service.login(unknown_user).await.is_err());
  database.close().await;
}

#[tokio::test]
async fn login_issues_distinct_tokens_for_each_session() {
  let (database, service, _pg) = setup().await;

  let first = service.login(credentials(PASSWORD)).await.unwrap();
  let second = service.login(credentials(PASSWORD)).await.unwrap();

  assert_ne!(first.token.expose_secret(), second.token.expose_secret());
  assert_ne!(first.session.id, second.session.id);
  assert!(service.authenticate(&first.token).await.is_ok());
  assert!(service.authenticate(&second.token).await.is_ok());
  database.close().await;
}

#[tokio::test]
async fn logging_in_beyond_the_active_session_limit_revokes_the_oldest() {
  let (database, service, _pg) = setup().await;

  let first = service.login(credentials(PASSWORD)).await.unwrap();
  let second = service.login(credentials(PASSWORD)).await.unwrap();
  let third = service.login(credentials(PASSWORD)).await.unwrap();
  let fourth = service.login(credentials(PASSWORD)).await.unwrap();

  assert!(service.authenticate(&first.token).await.is_err());
  assert!(service.authenticate(&second.token).await.is_ok());
  assert!(service.authenticate(&third.token).await.is_ok());
  assert!(service.authenticate(&fourth.token).await.is_ok());
  database.close().await;
}

#[tokio::test]
async fn logout_revokes_the_session_everywhere() {
  let (database, service, _pg) = setup().await;
  let login = service.login(credentials(PASSWORD)).await.unwrap();

  assert!(service.authenticate(&login.token).await.is_ok());
  service.logout(&login.session.token_hash).await.unwrap();
  assert!(service.authenticate(&login.token).await.is_err());

  // A different instance with an empty cache must reject the revoked token,
  // which requires the session id persisted at login to match the one revoked.
  let other = AdminAuthService::new(
    database.clone(),
    admin_config(&hash_password(&SecretString::from(PASSWORD)).unwrap()),
  );
  assert!(other.authenticate(&login.token).await.is_err());

  let pool = &database.0;
  let revoked: i64 = sqlx::query_scalar(
    "SELECT count(*) FROM admin_sessions WHERE id = $1 AND revoked_at IS NOT NULL",
  )
  .bind(login.session.id.to_string())
  .fetch_one(pool)
  .await
  .unwrap();
  assert_eq!(revoked, 1);
  database.close().await;
}

#[tokio::test]
async fn logout_is_idempotent_and_ignores_unknown_tokens() {
  let (database, service, _pg) = setup().await;
  let login = service.login(credentials(PASSWORD)).await.unwrap();

  service.logout(&login.session.token_hash).await.unwrap();
  service.logout(&login.session.token_hash).await.unwrap();
  service
    .logout(&SecretString::from("unknown-token"))
    .await
    .unwrap();
  database.close().await;
}

#[tokio::test]
async fn authenticate_rejects_unknown_token() {
  let (database, service, _pg) = setup().await;

  assert!(
    service
      .authenticate(&SecretString::from("unknown"))
      .await
      .is_err()
  );
  database.close().await;
}

#[tokio::test]
async fn logout_from_a_cold_cache_revokes_the_persisted_session() {
  let (database, service, _pg) = setup().await;
  let login = service.login(credentials(PASSWORD)).await.unwrap();
  let other = AdminAuthService::new(database, admin_config("unused-during-logout"));

  other.logout(&login.session.token_hash).await.unwrap();
  assert!(other.authenticate(&login.token).await.is_err());
}
