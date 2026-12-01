use std::process::{Command, Output};

fn command(directory: &std::path::Path) -> Command {
  let mut command = Command::new(env!("CARGO_BIN_EXE_planneriti-server-rust"));
  command
    .current_dir(directory)
    .env_clear()
    // Port 1 is closed on loopback, so any database connection fails fast.
    .env("DB_HOST", "127.0.0.1")
    .env("DB_PORT", "1")
    .env("DB_NAME", "planneriti_test")
    .env("DB_USER", "planneriti_test")
    .env("DB_PASSWORD", "disposable-test-password")
    .env("DB_SSL_MODE", "disable")
    .env("DB_ACQUIRE_TIMEOUT", "1")
    .env("API_KEY", "local-test-api-key-with-32-characters")
    .env("ADMIN_SESSION_IDLE_TIMEOUT", "30m")
    .env("ADMIN_SESSION_MAX_LIFETIME", "8h")
    .env("ADMIN_SESSION_RETENTION", "30d")
    .env("ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL", "5m")
    .env("ADMIN_SESSION_CLEANUP_RETRY_INTERVAL", "5m")
    .env("ADMIN_USERNAME", "admin")
    .env("ADMIN_PASSWORD_HASH", "hash")
    .env("RATE_LIMIT_GENERAL_REPLENISH", "12s")
    .env("RATE_LIMIT_GENERAL_BURST", "60")
    .env("RATE_LIMIT_ADMIN_AUTH_REPLENISH", "12s")
    .env("RATE_LIMIT_ADMIN_AUTH_BURST", "60")
    .env("RATE_LIMIT_ADMIN_SESSION_IP_REPLENISH", "2s")
    .env("RATE_LIMIT_ADMIN_SESSION_IP_BURST", "30")
    .env("RATE_LIMIT_ADMIN_SESSION_ID_REPLENISH", "4s")
    .env("RATE_LIMIT_ADMIN_SESSION_ID_BURST", "15")
    .env("RATE_LIMIT_EXPENSIVE_REPLENISH", "12s")
    .env("RATE_LIMIT_EXPENSIVE_BURST", "5");
  command
}

fn assert_redacted_failure(output: Output, expected: &str) {
  assert!(!output.status.success());
  let text = format!(
    "{}{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
  assert!(text.contains(expected), "{text}");
  assert!(!text.contains("super-secret-value"), "{text}");
}

#[test]
fn startup_rejects_invalid_config_before_opening_database() {
  let directory = tempfile::tempdir().unwrap();
  let output = command(directory.path())
    .env("SERVER_PORT", "super-secret-value")
    .output()
    .unwrap();
  assert_redacted_failure(output, "SERVER_PORT");
}

#[test]
fn malformed_dotenv_errors_do_not_print_the_source_line() {
  let directory = tempfile::tempdir().unwrap();
  let path = directory.path().join("malformed.env");
  std::fs::write(&path, "PASSWORD='super-secret-value").unwrap();
  let output = command(directory.path())
    .arg("--env-path")
    .arg(&path)
    .output()
    .unwrap();
  assert_redacted_failure(output, "Failed to load environment file");
}

#[test]
fn missing_environment_file_and_missing_database_fail_closed() {
  let directory = tempfile::tempdir().unwrap();
  let output = command(directory.path())
    .arg("--env-path")
    .arg(directory.path().join("absent.env"))
    .output()
    .unwrap();
  assert_redacted_failure(output, "Failed to load environment file");
  let output = command(directory.path()).output().unwrap();
  assert_redacted_failure(output, "Failed to initialize database");
}
