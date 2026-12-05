use chrono::Duration;
use pretty_assertions::assert_eq;

use super::*;

fn config(values: &[(&str, &str)]) -> Result<Config> {
  let mut source = std::collections::BTreeMap::from([
    ("DB_HOST", "localhost"),
    ("DB_NAME", "test"),
    ("DB_USER", "test"),
    ("DB_PASSWORD", "secret-password"),
    ("API_KEY", "a-reproducible-test-key-with-32-characters"),
    ("ADMIN_SESSION_IDLE_TIMEOUT", "30m"),
    ("ADMIN_SESSION_MAX_LIFETIME", "8h"),
    ("ADMIN_SESSION_RETENTION", "30d"),
    ("ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL", "5m"),
    ("ADMIN_SESSION_CLEANUP_RETRY_INTERVAL", "5m"),
    ("ADMIN_USERNAME", "admin"),
    (
      "ADMIN_PASSWORD_HASH",
      "$argon2id$v=19$m=19456,t=2,p=1$gLQ7X93jwuH9bL/SahbP1g$WOrobdWrRwM72wUN9VgkAq9/UVRMVoskBI8Q0av7T3I",
    ),
    ("RATE_LIMIT_GENERAL_BURST", "60"),
    ("RATE_LIMIT_GENERAL_REPLENISH", "12s"),
    ("RATE_LIMIT_ADMIN_AUTH_BURST", "60"),
    ("RATE_LIMIT_ADMIN_AUTH_REPLENISH", "12s"),
    ("RATE_LIMIT_ADMIN_SESSION_IP_BURST", "30"),
    ("RATE_LIMIT_ADMIN_SESSION_IP_REPLENISH", "2s"),
    ("RATE_LIMIT_ADMIN_SESSION_ID_BURST", "15"),
    ("RATE_LIMIT_ADMIN_SESSION_ID_REPLENISH", "4s"),
    ("RATE_LIMIT_EXPENSIVE_BURST", "5"),
    ("RATE_LIMIT_EXPENSIVE_REPLENISH", "12s"),
  ]);
  source.extend(values.iter().copied());
  Config::from_source(|name| Ok(source.get(name).map(|value| (*value).to_owned())))
}

#[test]
fn development_applies_defaults_and_parses_admin_settings() {
  let value = config(&[]).unwrap();
  assert!(!value.production);
  assert_eq!(value.server.host, IpAddr::from([127, 0, 0, 1]));
  assert_eq!(value.server.port, 3000);
  assert_eq!(value.database.pool.max_connections, 5);
  assert_eq!(value.database.port, 5432);
  assert_eq!(value.database.tls, PostgresTls::VerifyFull);
  assert_eq!(value.http.max_body_bytes, 1024 * 1024);
  assert_eq!(value.admin.auth.username, "admin");
  assert_eq!(value.admin.session.idle_timeout, Duration::minutes(30));
  assert_eq!(value.admin.session.max_lifetime, Duration::hours(8));
  assert_eq!(value.admin.session.retention, Duration::days(30));
  assert_eq!(
    value.admin.session.last_used_update_interval,
    Duration::minutes(5)
  );
}

#[test]
fn rejects_invalid_settings_without_echoing_values() {
  for (name, value) in [
    ("APP_ENV", "secret-invalid-mode"),
    ("API_KEY", ""),
    ("API_KEY", "bad key"),
    ("SERVER_HOST", "secret-invalid-host"),
    ("SERVER_PORT", "secret-invalid-port"),
    ("SERVER_PORT", "0"),
    ("SERVER_PORT", "65536"),
    ("DEBUG", "secret-invalid-bool"),
    ("DB_MIN_CONNECTIONS", "6"),
    ("DB_MIN_CONNECTIONS", "-1"),
    ("DB_MAX_CONNECTIONS", "0"),
    ("DB_MAX_CONNECTIONS", "1001"),
    ("DB_ACQUIRE_TIMEOUT", "0"),
    ("DB_IDLE_TIMEOUT", "0"),
    ("DB_MAX_LIFETIME", "0"),
    ("DB_STATEMENT_TIMEOUT", "0"),
    ("HTTP_REQUEST_TIMEOUT", "0"),
    ("HTTP_REQUEST_TIMEOUT", "30"),
    ("HTTP_MAX_BODY_BYTES", "0"),
    ("HTTP_MAX_BODY_BYTES", "16777217"),
    ("SCHEDULE_EXPIRY_MS", "0"),
    ("SCHEDULE_EXPIRY_MS", "604800001"),
    ("ADMIN_SESSION_IDLE_TIMEOUT", "secret-invalid-duration"),
    ("ADMIN_MAX_ACTIVE_SESSIONS", "0"),
    ("ADMIN_SESSION_CLEANUP_RETRY_INTERVAL", "-1s"),
    ("RATE_LIMIT_GENERAL_REPLENISH", "500ms"),
    ("RATE_LIMIT_GENERAL_REPLENISH", "1d 1s"),
    ("RATE_LIMIT_GENERAL_BURST", "100001"),
    ("TRUSTED_PROXY_IPS", "secret-invalid-proxy"),
    ("ADMIN_PASSWORD_HASH", "secret-invalid-hash"),
    ("ADMIN_SESSION_IDLE_TIMEOUT", "0m"),
    ("ADMIN_SESSION_MAX_LIFETIME", "-1h"),
    ("ADMIN_SESSION_RETENTION", "0d"),
    ("ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL", "0s"),
    // idle_timeout (10h) exceeds max_lifetime (8h).
    ("ADMIN_SESSION_IDLE_TIMEOUT", "10h"),
    // last_used_update_interval (1h) exceeds idle_timeout (30m).
    ("ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL", "1h"),
    ("ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL", "30m"),
    ("ADMIN_USERNAME", ""),
    ("ADMIN_PASSWORD_HASH", ""),
    ("ALLOWED_HOSTS", "*"),
    ("ALLOWED_HOSTS", "https://example.com"),
    ("ALLOWED_HOSTS", "example.com:443"),
    ("ALLOWED_HOSTS", "foo..com"),
    ("ALLOWED_HOSTS", "user@example.com"),
    ("FRONTEND_ORIGIN", "*"),
    ("FRONTEND_ORIGIN", "https://example.com/"),
    ("FRONTEND_ORIGIN", "https://example.com/path"),
    ("FRONTEND_ORIGIN", "https://example.com#fragment"),
    ("FRONTEND_ORIGIN", "https://example.com?token=secret-token"),
    ("FRONTEND_ORIGIN", "https://user:secret@example.com"),
    ("FRONTEND_ORIGIN", "file:///tmp/file"),
  ] {
    let error = config(&[(name, value)])
      .err()
      .unwrap_or_else(|| panic!("accepted invalid {name}"));
    assert!(error.to_string().contains(name), "{name}: {error}");
    assert!(!format!("{error:?}").contains("secret-"), "leaked {name}");
  }
}

#[test]
fn production_requires_hosts_and_strong_api_key() {
  assert!(config(&[("APP_ENV", "production")]).is_err());
  assert!(
    config(&[
      ("APP_ENV", "production"),
      ("ALLOWED_HOSTS", "api.example.com"),
      ("API_KEY", "short")
    ])
    .is_err()
  );
  assert!(
    config(&[
      ("APP_ENV", "production"),
      ("ALLOWED_HOSTS", "api.example.com"),
      ("DEBUG", "true")
    ])
    .is_err()
  );
  let value = config(&[
    ("APP_ENV", "production"),
    ("ALLOWED_HOSTS", "API.example.com,*.school.example"),
    ("FRONTEND_ORIGIN", "https://app.example.com"),
  ])
  .unwrap();
  assert!(value.production);
  assert_eq!(
    value.http.allowed_hosts,
    ["api.example.com", "*.school.example"]
  );
  assert_eq!(
    value
      .http
      .frontend_origin
      .as_ref()
      .map(|origin| origin.to_str().unwrap()),
    Some("https://app.example.com")
  );
}

#[test]
fn frontend_origin_is_required_only_in_production() {
  let development = config(&[]).unwrap();
  assert_eq!(development.http.frontend_origin, None);

  let error = config(&[
    ("APP_ENV", "production"),
    ("ALLOWED_HOSTS", "api.example.com"),
  ])
  .err()
  .unwrap();
  assert!(error.to_string().contains("FRONTEND_ORIGIN"));

  let production = config(&[
    ("APP_ENV", "production"),
    ("ALLOWED_HOSTS", "api.example.com"),
    ("FRONTEND_ORIGIN", "https://admin.jagged.site"),
  ])
  .unwrap();
  assert_eq!(
    production
      .http
      .frontend_origin
      .as_ref()
      .unwrap()
      .to_str()
      .unwrap(),
    "https://admin.jagged.site"
  );
}

#[test]
fn postgres_tls_and_required_fields_are_validated() {
  let base = [
    ("DB_HOST", "localhost"),
    ("DB_NAME", "test"),
    ("DB_USER", "test"),
    ("DB_PASSWORD", "secret-password"),
  ];
  let config = config(&base).unwrap();
  assert!(matches!(
    config.database,
    DatabaseConfig {
      tls: PostgresTls::VerifyFull,
      port: 5432,
      ..
    }
  ));
  let mut values = base.to_vec();
  assert!(self::config(&values).is_ok());
  values.push(("DB_SSL_MODE", "disable"));
  assert!(self::config(&values).is_ok());
  values.push(("APP_ENV", "production"));
  values.push(("ALLOWED_HOSTS", "api.example.com"));
  assert!(self::config(&values).is_err());
  for (name, value) in [
    ("DB_PORT", "0"),
    ("DB_PORT", "65536"),
    ("DB_PASSWORD", ""),
    ("DB_SSL_MODE", "require"),
    ("DB_SSL_ROOT_CERT", "/nonexistent/certificate.pem"),
  ] {
    let mut values = base.to_vec();
    values.push((name, value));
    assert!(
      self::config(&values)
        .err()
        .unwrap()
        .to_string()
        .contains(name)
    );
  }
}

#[test]
fn postgres_root_certificate_must_be_a_readable_file() {
  let directory = tempfile::tempdir().unwrap();
  let certificate = directory.path().join("root.pem");
  std::fs::write(&certificate, "certificate").unwrap();
  let certificate = certificate.to_str().unwrap();

  let value = config(&[
    ("DB_HOST", "localhost"),
    ("DB_NAME", "test"),
    ("DB_USER", "test"),
    ("DB_PASSWORD", "secret-password"),
    ("DB_SSL_ROOT_CERT", certificate),
  ])
  .unwrap();
  assert!(matches!(
    value.database,
    DatabaseConfig {
      root_cert: Some(path),
      ..
    } if path == std::path::Path::new(certificate)
  ));

  let directory = directory.path().to_str().unwrap();
  let error = config(&[
    ("DB_HOST", "localhost"),
    ("DB_NAME", "test"),
    ("DB_USER", "test"),
    ("DB_PASSWORD", "secret-password"),
    ("DB_SSL_ROOT_CERT", directory),
  ])
  .err()
  .unwrap();
  assert!(error.to_string().contains("DB_SSL_ROOT_CERT"));
}

#[test]
fn rate_limit_configuration_maps_each_scope_to_its_own_policy() {
  let config = config(&[
    ("RATE_LIMIT_GENERAL_BURST", "11"),
    ("RATE_LIMIT_GENERAL_REPLENISH", "1s"),
    ("RATE_LIMIT_ADMIN_AUTH_BURST", "22"),
    ("RATE_LIMIT_ADMIN_AUTH_REPLENISH", "2s"),
    ("RATE_LIMIT_ADMIN_SESSION_IP_BURST", "33"),
    ("RATE_LIMIT_ADMIN_SESSION_IP_REPLENISH", "3s"),
    ("RATE_LIMIT_ADMIN_SESSION_ID_BURST", "44"),
    ("RATE_LIMIT_ADMIN_SESSION_ID_REPLENISH", "4s"),
    ("RATE_LIMIT_EXPENSIVE_BURST", "55"),
    ("RATE_LIMIT_EXPENSIVE_REPLENISH", "5s"),
  ])
  .unwrap();
  let limits = config.http.rate_limits;
  for (limit, burst, seconds) in [
    (limits.general, 11, 1),
    (limits.admin_auth, 22, 2),
    (limits.admin_session.ip, 33, 3),
    (limits.admin_session.session_id, 44, 4),
    (limits.expensive, 55, 5),
  ] {
    assert_eq!(limit.burst.get(), burst);
    assert_eq!(limit.replenish, Duration::seconds(seconds));
  }
}
