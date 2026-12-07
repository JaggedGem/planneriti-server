mod common;

use std::process::{Command, Output};

fn isolated_command(directory: &std::path::Path) -> Command {
  let mut command = Command::new(env!("CARGO_BIN_EXE_planneriti-server-rust"));
  command.current_dir(directory).env_clear();
  if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
    command.env("LLVM_PROFILE_FILE", profile);
  }
  command
}

fn command(directory: &std::path::Path) -> Command {
  let mut command = isolated_command(directory);
  command
    // Port 1 is closed on loopback, so any database connection fails fast.
    .env("DB_HOST", "127.0.0.1")
    .env("DB_PORT", "1")
    .env("DB_NAME", "planneriti_test")
    .env("DB_USER", "planneriti_test")
    .env("DB_PASSWORD", "disposable-test-password")
    .env("DB_SSL_MODE", "disable")
    .env("DB_ACQUIRE_TIMEOUT", "1")
    .env("API_KEY", "local-test-api-key-with-32-characters")
    .env("ADMIN_USERNAME", "admin")
    .env("ADMIN_PASSWORD_HASH", "$argon2id$v=19$m=19456,t=2,p=1$gLQ7X93jwuH9bL/SahbP1g$WOrobdWrRwM72wUN9VgkAq9/UVRMVoskBI8Q0av7T3I");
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

#[test]
fn hash_password_cli_prints_a_verifiable_argon2id_hash_without_environment() {
  use argon2::{
    Argon2,
    password_hash::{PasswordVerifier, phc::PasswordHash},
  };

  let directory = tempfile::tempdir().unwrap();
  let password = "a disposable CLI test password";
  use std::{io::Write, process::Stdio};

  let mut child = isolated_command(directory.path())
    .arg("--hash-password")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
  writeln!(child.stdin.take().unwrap(), "{password}").unwrap();
  let output = child.wait_with_output().unwrap();

  assert!(output.status.success(), "{:?}", output.stderr);
  assert!(output.stderr.is_empty());
  let stdout = String::from_utf8(output.stdout).unwrap();
  assert_eq!(stdout.lines().count(), 1);
  let hash = PasswordHash::new(stdout.trim_end()).unwrap();
  assert_eq!(hash.algorithm.as_str(), "argon2id");
  Argon2::default()
    .verify_password(password.as_bytes(), &hash)
    .unwrap();
}

#[test]
fn explicit_dotenv_file_supplies_configuration() {
  let directory = tempfile::tempdir().unwrap();
  let path = directory.path().join("planneriti.env");
  std::fs::write(&path, "SERVER_PORT=super-secret-value\n").unwrap();

  let output = command(directory.path())
    .arg("--env-path")
    .arg(path)
    .output()
    .unwrap();
  assert_redacted_failure(output, "Invalid SERVER_PORT");
}

#[test]
fn startup_loads_toml_from_working_directory_or_explicit_path() {
  let directory = tempfile::tempdir().unwrap();
  let config_directory = directory.path().join("config");
  std::fs::create_dir(&config_directory).unwrap();
  std::fs::write(
    config_directory.join("default.toml"),
    "[quorum.consensus]\nmin_agreement_bps = 10001",
  )
  .unwrap();
  let output = command(directory.path()).output().unwrap();
  assert_redacted_failure(output, "quorum.consensus.min_agreement_bps");

  let path = directory.path().join("explicit.toml");
  let output = command(directory.path())
    .arg("--config-path")
    .arg(&path)
    .output()
    .unwrap();
  assert_redacted_failure(output, "Failed to read TOML configuration");

  for (input, expected) in [
    (
      "[quorum]\nevaluation_interval = 'super-secret-value",
      "Invalid TOML syntax at line 2",
    ),
    (
      "[quorum]\nevaluation_interval = 'super-secret-value'",
      "quorum.evaluation_interval",
    ),
    (
      "[quorum]\nevalution_interval = 'super-secret-value'",
      "quorum.evalution_interval",
    ),
  ] {
    std::fs::write(&path, input).unwrap();
    let output = command(directory.path())
      .arg("--config-path")
      .arg(&path)
      .output()
      .unwrap();
    assert_redacted_failure(output, expected);
  }

  std::fs::write(&path, "[quorum]\nenabled = false").unwrap();
  let output = command(directory.path())
    .arg("--config-path")
    .arg(&path)
    .output()
    .unwrap();
  assert_redacted_failure(output, "Failed to initialize database");
}

#[cfg(unix)]
#[test]
fn non_unicode_environment_value_is_rejected_without_disclosure() {
  use std::{ffi::OsString, os::unix::ffi::OsStringExt};

  let directory = tempfile::tempdir().unwrap();
  let mut value = b"super-secret-value".to_vec();
  value.push(0xff);
  let output = command(directory.path())
    .env("SERVER_PORT", OsString::from_vec(value))
    .output()
    .unwrap();
  assert_redacted_failure(output, "Invalid environment variable: SERVER_PORT");
}

#[tokio::test]
async fn occupied_port_keeps_the_bind_error_and_closes_the_pool() {
  use secrecy::ExposeSecret;
  use tokio::{
    net::TcpListener,
    time::{Duration, timeout},
  };

  let directory = tempfile::tempdir().unwrap();
  let reservation = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = reservation.local_addr().unwrap();
  let pg = pgtemp::PgTempDB::async_new().await;
  let database = common::postgres_config_from_pg(&pg, "postgres");

  let mut process = command(directory.path());
  process
    .env("DB_HOST", &database.host)
    .env("DB_PORT", database.port.to_string())
    .env("DB_NAME", &database.name)
    .env("DB_USER", database.user.expose_secret())
    .env("DB_PASSWORD", database.password.expose_secret())
    .env("DB_ACQUIRE_TIMEOUT", "5")
    .env("SERVER_PORT", address.port().to_string());
  let output = timeout(
    Duration::from_secs(10),
    tokio::process::Command::from(process)
      .kill_on_drop(true)
      .output(),
  )
  .await
  .unwrap()
  .unwrap();

  assert!(!output.status.success());
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    stderr.contains(&format!("Failed to bind to {address}")),
    "{stderr}"
  );
  let stdout = String::from_utf8_lossy(&output.stdout);
  assert!(
    stdout.contains("Database connection pool closed"),
    "{stdout}"
  );
}
