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
use tokio::{
  net::TcpListener,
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

#[tokio::main]
async fn main() -> Result<()> {
  let args = Arguments::parse();

  let config = Config::load(args.env_path.as_deref())?;

  // Initialize tracing after loading the environment
  logging::init()?;

  let database = Database::connect(&config.database, args.create_db).await?;

  tracing::info!("Database connected successfully");

  let address = SocketAddr::new(config.server.host, config.server.port);

  let router = build_router(AppState {
    config: Arc::new(config),
    database: database.clone(),
  });

  let tcp_listener = TcpListener::bind(address)
    .await
    .with_context(|| format!("Failed to bind to {address}"))?;

  tracing::info!(
    address = %tcp_listener.local_addr()?,
    "HTTP server listening"
  );

  let server_result = axum::serve(tcp_listener, router)
    .with_graceful_shutdown(shutdown::shutdown_signal())
    .await;

  tracing::info!("HTTP server stopped");

  match timeout(Duration::from_secs(10), database.close()).await {
    Ok(()) => tracing::info!("Database connection pool closed"),
    Err(_) => tracing::warn!("Database pool shutdown timed out"),
  }

  server_result?;

  anyhow::Ok(())
}
