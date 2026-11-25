use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use clap::Parser;
use planneriti_server_rust::{
  config::Config,
  db::Database,
  http::{AppState, ScheduleState, build_router},
  integrations::ceiti::CeitiClient,
  logging, server,
  services::schedule::{ScheduleService, cache::ScheduleCache},
  shutdown,
};
use tokio::net::TcpListener;

#[derive(Debug, Parser)]
#[command(version, about = "The PlannerITI Server")]
struct Arguments {
  #[arg(long = "env-path")]
  env_path: Option<PathBuf>,
  /// Explicitly permit creating a missing SQLite database file.
  #[arg(long = "create-db")]
  create_db: bool,
}

async fn run_server(config: Config, database: Database) -> Result<()> {
  let address = SocketAddr::new(config.server.host, config.server.port);
  let listener = TcpListener::bind(address)
    .await
    .with_context(|| format!("Failed to bind to {address}"))?;
  let cache = ScheduleCache::new();
  let schedule_service = Arc::new(ScheduleService::new(
    CeitiClient::new(),
    database.clone(),
    config.clone(),
    cache.clone(),
  ));
  let router = build_router(AppState {
    config: Arc::new(config),
    database,
    schedule: ScheduleState {
      service: schedule_service,
      cache,
    },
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
  // dotenv mutates the process environment. Load it before Tokio starts worker
  // threads, rather than doing so inside a #[tokio::main] function.
  let config = Config::load(args.env_path.as_deref())?;
  logging::init()?;
  tokio::runtime::Builder::new_multi_thread()
    .enable_all()
    .build()
    .context("Failed to initialize async runtime")?
    .block_on(run(config, args.create_db))
}

async fn run(config: Config, create_db: bool) -> Result<()> {
  let database = Database::connect(&config.database, create_db)
    .await
    .context("Failed to initialize database")?;
  database
    .migrate()
    .await
    .context("Failed to initialize database schema")?;
  tracing::info!("Database connected successfully");
  let server_result = run_server(config, database.clone()).await;
  let close_result = shutdown::close_database(&database).await;
  // Preserve the original server failure even when closing the pool also fails.
  if let Err(error) = &close_result {
    tracing::error!(%error, "Database shutdown failed");
  }
  server_result.and(close_result)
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
    assert!(!defaults.create_db);

    let explicit =
      Arguments::try_parse_from(["server", "--env-path", "/tmp/test.env", "--create-db"]).unwrap();
    assert_eq!(explicit.env_path, Some(PathBuf::from("/tmp/test.env")));
    assert!(explicit.create_db);

    assert!(Arguments::try_parse_from(["server", "--unknown"]).is_err());
  }
}
