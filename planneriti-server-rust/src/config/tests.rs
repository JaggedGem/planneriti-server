use chrono::Duration;
use pretty_assertions::assert_eq;

use super::*;

fn config(values: &[(&str, &str)]) -> Result<Config> {
  config_with_file(values, FileConfig::defaults())
}

fn config_with_file(values: &[(&str, &str)], file: FileConfig) -> Result<Config> {
  let mut source = std::collections::BTreeMap::from([
    ("DB_HOST", "localhost"),
    ("DB_NAME", "test"),
    ("DB_USER", "test"),
    ("DB_PASSWORD", "secret-password"),
    ("API_KEY", "a-reproducible-test-key-with-32-characters"),
    ("ADMIN_USERNAME", "admin"),
    (
      "ADMIN_PASSWORD_HASH",
      "$argon2id$v=19$m=19456,t=2,p=1$gLQ7X93jwuH9bL/SahbP1g$WOrobdWrRwM72wUN9VgkAq9/UVRMVoskBI8Q0av7T3I",
    ),
  ]);
  source.extend(values.iter().copied());
  Config::from_source(
    |name| Ok(source.get(name).map(|value| (*value).to_owned())),
    file,
  )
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
  assert_eq!(value.admin.session.idle_timeout, Duration::days(7));
  assert_eq!(value.admin.session.max_lifetime, Duration::days(30));
  assert_eq!(value.admin.session.retention, Duration::days(7));
  assert_eq!(
    value.admin.session.last_used_update_interval,
    Duration::minutes(3)
  );
  assert!(value.quorum.enabled);
  assert!(!value.quorum.automatic_publication);
  assert_eq!(value.quorum.consensus.max_duration, Duration::hours(24));
  assert_eq!(value.quorum.consensus.min_agreement_bps, 7500);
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
    ("ADMIN_SESSION_IDLE_TIMEOUT", "31d"),
    ("ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL", "8d"),
    ("ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL", "7d"),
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

#[test]
fn partial_toml_merges_nested_settings_and_environment_can_override_them() {
  let directory = tempfile::tempdir().unwrap();
  let path = directory.path().join("site.toml");
  std::fs::write(
    &path,
    r#"
[quorum]
enabled = false
evaluation_interval = "10m"

[quorum.reputation.voting_weights]
trusted = 8

[database.pool]
max_connections = 12

[http]
allowed_hosts = ["API.example.com", "*.school.example"]
trusted_proxy_ips = ["::ffff:192.0.2.1"]
frontend_origin = "https://admin.example.com"

[http.rate_limits.admin_session.ip]
burst = 6

[admin.session]
idle_timeout = "2d"

[schedule]
cache_expiry_ms = 2000
"#,
  )
  .unwrap();
  let file = FileConfig::load(Some(&path)).unwrap();
  let config = config_with_file(
    &[("APP_ENV", "production"), ("DB_MAX_CONNECTIONS", "8")],
    file,
  )
  .unwrap();

  assert!(!config.quorum.enabled);
  assert_eq!(config.quorum.evaluation_interval, Duration::minutes(10));
  assert_eq!(config.quorum.consensus.min_duration, Duration::minutes(30));
  assert_eq!(config.quorum.reputation.voting_weights.trusted, 8);
  assert_eq!(config.quorum.reputation.voting_weights.established, 2);
  assert_eq!(config.database.pool.max_connections, 8);
  assert_eq!(config.database.pool.statement_timeout_secs, 10);
  assert_eq!(
    config.http.allowed_hosts,
    ["api.example.com", "*.school.example"]
  );
  assert_eq!(
    config.http.trusted_proxy_ips,
    [IpAddr::from([192, 0, 2, 1])]
  );
  assert_eq!(
    config.http.frontend_origin.unwrap(),
    "https://admin.example.com"
  );
  assert_eq!(config.http.rate_limits.admin_session.ip.burst.get(), 6);
  assert_eq!(
    config.http.rate_limits.admin_session.ip.replenish,
    Duration::seconds(2)
  );
  assert_eq!(
    config.http.rate_limits.admin_session.session_id.burst.get(),
    15
  );
  assert_eq!(config.admin.session.idle_timeout, Duration::days(2));
  assert_eq!(config.schedule_expiry_ms, 2000);
}

#[test]
fn quorum_rejects_invalid_policy_values() {
  let directory = tempfile::tempdir().unwrap();
  let path = directory.path().join("invalid.toml");
  for (input, field) in [
    (
      "[quorum]\nevaluation_interval = '0s'",
      "quorum.evaluation_interval",
    ),
    (
      "[quorum.consensus]\nmin_duration = '25h'",
      "quorum.consensus.min_duration",
    ),
    (
      "[quorum.consensus]\nmin_agreement_bps = 10001",
      "quorum.consensus.min_agreement_bps",
    ),
    (
      "[quorum.publication]\nstale_after = '12h'",
      "quorum.publication.stale_after",
    ),
    (
      "[quorum.contributors]\nmax_reputation = 15",
      "quorum.contributors.established_min_reputation",
    ),
    (
      "[quorum.challenges]\ncapacity = 0",
      "quorum.challenges.capacity",
    ),
  ] {
    std::fs::write(&path, input).unwrap();
    let file = FileConfig::load(Some(&path)).unwrap();
    let error = config_with_file(&[], file).unwrap_err();
    assert!(error.to_string().contains(field), "{error}");
  }
}
