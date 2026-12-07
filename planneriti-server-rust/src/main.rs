use std::{
  io::{self, IsTerminal, Read},
  net::SocketAddr,
  path::PathBuf,
  sync::Arc,
};

use anyhow::{Context, Result, ensure};
use clap::Parser;
use planneriti_server_rust::{
  cleanup::spawn_cleanup_task,
  config::Config,
  db::{Database, repositories::admin_session::SessionPolicy},
  http::{AppState, ScheduleState, build_router},
  integrations::ceiti::CeitiClient,
  logging, server,
  services::{
    admin::{
      AdminAuthService,
      credentials::{MAX_PASSWORD_BYTES, hash_password},
    },
    schedule::{DateOverrideService, ScheduleService, cache::ScheduleCache},
  },
  shutdown,
};
use secrecy::{SecretString, zeroize::Zeroizing};
use tokio::net::TcpListener;

#[derive(Debug, Parser)]
#[command(version, about = "The PlannerITI Server")]
struct Arguments {
  #[arg(long = "env-path")]
  env_path: Option<PathBuf>,
  /// Load TOML settings from this file. Defaults to config/default.toml if present.
  #[arg(long, value_name = "FILE")]
  config_path: Option<PathBuf>,
  /// Read a password from stdin, print its Argon2id hash for
  /// `ADMIN_PASSWORD_HASH`, and exit.
  #[arg(long)]
  hash_password: bool,
}

async fn run_server(
  config: Config,
  database: Database,
  schedule_cache: ScheduleCache,
) -> Result<()> {
  let address = SocketAddr::new(config.server.host, config.server.port);
  let listener = TcpListener::bind(address)
    .await
    .with_context(|| format!("Failed to bind to {address}"))?;
  let schedule_service = Arc::new(ScheduleService::new(
    CeitiClient::new().context("Failed to initialize the CEITI HTTP client")?,
    database.clone(),
    config.schedule_expiry_ms,
    schedule_cache,
  ));
  let override_service = Arc::new(DateOverrideService::new(database.clone()));
  let admin_auth_service = AdminAuthService::new(database.clone(), config.admin.clone());
  let router = build_router(AppState {
    config: Arc::new(config),
    database,
    schedule: ScheduleState {
      service: schedule_service,
      overrides: override_service,
    },
    admin: Arc::new(admin_auth_service),
  });
  tracing::info!(address = %listener.local_addr()?, "HTTP server listening");
  server::serve(
    listener,
    router,
    shutdown::shutdown_signal(),
    server::HTTP_SHUTDOWN_TIMEOUT,
  )
  .await
}

fn main() -> Result<()> {
  let args = Arguments::parse();

  if args.hash_password {
    hash_password_command()?;

    return Ok(());
  }

  // dotenv mutates the process environment. Load it before Tokio starts worker
  // threads, rather than doing so inside a #[tokio::main] function.
  let config = Config::load_with_config(args.env_path.as_deref(), args.config_path.as_deref())?;
  logging::init()?;
  tokio::runtime::Builder::new_multi_thread()
    .enable_all()
    .build()
    .context("Failed to initialize async runtime")?
    .block_on(run(config))
}

/// Reads a password from stdin and prints its Argon2id PHC hash for use as
/// `ADMIN_PASSWORD_HASH`.
fn hash_password_command() -> Result<()> {
  let stdin = io::stdin();
  ensure!(
    !stdin.is_terminal(),
    "Pipe the password from a password manager or another secure input source"
  );
  let mut input = Zeroizing::new(String::new());
  stdin
    .lock()
    .take((MAX_PASSWORD_BYTES + 3) as u64)
    .read_to_string(&mut input)
    .context("Failed to read the password as UTF-8")?;
  let password = input
    .strip_suffix("\r\n")
    .or_else(|| input.strip_suffix('\n'))
    .unwrap_or(&input);
  ensure!(
    !password.is_empty() && password.len() <= MAX_PASSWORD_BYTES,
    "Password must contain 1 to {MAX_PASSWORD_BYTES} bytes"
  );
  let password = SecretString::from(password);
  let hash = hash_password(&password).context("Failed to hash the password")?;
  println!("{hash}");

  Ok(())
}

async fn run(config: Config) -> Result<()> {
  let database = Database::connect(&config.database)
    .await
    .context("Failed to initialize database")?;
  database
    .migrate()
    .await
    .context("Failed to initialize database schema")?;
  tracing::info!("Database connected successfully");

  let cleanup_task = spawn_cleanup_task(
    Arc::new(database.clone()),
    SessionPolicy {
      idle_timeout: config.admin.session.idle_timeout,
      last_used_update_interval: config.admin.session.last_used_update_interval,
      max_lifetime: config.admin.session.max_lifetime,
      retention: config.admin.session.retention,
      max_active_sessions: config.admin.session.max_active_sessions,
    },
    config
      .cleanup_retry_interval
      .to_std()
      .context("Invalid cleanup retry interval")?,
  );
  let schedule_cache = ScheduleCache::new();
  let server_result = run_server(config, database.clone(), schedule_cache).await;
  let cleanup_abort = shutdown::abort_cleanup(cleanup_task).await;
  let db_close_result = shutdown::close_database(&database).await;
  // Preserve the original server failure even when closing the pool also fails.
  if let Err(error) = &db_close_result {
    tracing::error!(%error, "Database shutdown failed");
  }
  server_result.and(db_close_result).and(cleanup_abort)
}

#[cfg(test)]
mod tests {
  use super::Arguments;
  use clap::Parser;
  use pretty_assertions::assert_eq;
  use std::path::PathBuf;

  #[test]
  fn parses_default_and_explicit_arguments() {
    let defaults = Arguments::try_parse_from(["server"]).unwrap();
    assert_eq!(defaults.env_path, None);
    assert_eq!(defaults.config_path, None);
    assert!(!defaults.hash_password);

    let explicit = Arguments::try_parse_from([
      "server",
      "--env-path",
      "/tmp/test.env",
      "--config-path",
      "/tmp/test.toml",
    ])
    .unwrap();
    assert_eq!(explicit.env_path, Some(PathBuf::from("/tmp/test.env")));
    assert_eq!(explicit.config_path, Some(PathBuf::from("/tmp/test.toml")));
    assert!(!explicit.hash_password);

    let hashing = Arguments::try_parse_from(["server", "--hash-password"]).unwrap();
    assert!(hashing.hash_password);

    assert!(Arguments::try_parse_from(["server", "--unknown"]).is_err());
  }
}
