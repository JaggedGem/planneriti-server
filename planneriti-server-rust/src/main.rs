pub mod config;
pub mod db;
pub mod error;
pub mod http;
pub mod logging;
pub mod shutdown;

use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use clap::Parser;
use config::Config;
use db::Database;
use std::future::IntoFuture;
use tokio::{
  net::TcpListener,
  sync::oneshot,
  time::{Duration, timeout},
};

use crate::http::{AppState, build_router};

#[derive(Debug, Parser)]
#[command(version, about = "The PlannerITI Server")]
struct Arguments {
  #[arg(long = "env-path")]
  env_path: Option<PathBuf>,

  #[arg(long = "create-db")]
  pub create_db: bool,
}

const HTTP_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(30);

async fn run_server(config: Config, database: Database) -> Result<()> {
  let address = SocketAddr::new(config.server.host, config.server.port);

  let router = build_router(AppState {
    config: Arc::new(config),
    database,
  });

  let listener = TcpListener::bind(address)
    .await
    .with_context(|| format!("Failed to bind to {address}"))?;

  tracing::info!(
    address = %listener.local_addr()?,
    "HTTP server listening"
  );

  let (shutdown_tx, shutdown_rx) = oneshot::channel();

  let server = axum::serve(listener, router)
    .with_graceful_shutdown(async move {
      shutdown::shutdown_signal().await;
      let _ = shutdown_tx.send(());
    })
    .into_future();

  tokio::pin!(server);

  let result = tokio::select! {
    result = &mut server => {
      result.context("HTTP server failed")
    }

    _ = shutdown_rx => {
      tracing::info!("Waiting for active HTTP requests to finish");

      match timeout(HTTP_SHUTDOWN_TIMEOUT, &mut server).await {
        Ok(result) => result.context("HTTP server failed"),
        Err(_) => {
          tracing::warn!(
            "HTTP shutdown timed out; terminating remaining requests"
          );
          Ok(())
        }
      }
    }
  };

  tracing::info!("HTTP server stopped");

  result
}

#[tokio::main]
async fn main() -> Result<()> {
  let args = Arguments::parse();

  let config = Config::load(args.env_path.as_deref())?;

  logging::init()?;

  let database = Database::connect(&config.database, args.create_db)
    .await
    .context("Failed to initialize database")?;

  tracing::info!("Database connected successfully");

  let server_result = run_server(config, database.clone()).await;

  shutdown::close_database(&database).await;

  server_result
}
