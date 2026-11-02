pub mod config;
pub mod error;
pub mod http;
pub mod logging;
pub mod shutdown;

use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use anyhow::{Context, Ok, Result};
use clap::Parser;
use config::Config;
use tokio::net::TcpListener;

use crate::http::{AppState, build_router};

#[derive(Debug, Parser)]
#[command(version, about = "The PlannerITI Server")]
struct Arguments {
  #[arg(long = "env-path", short = 'e')]
  env_path: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<()> {
  let args = Arguments::parse();

  let config = Config::load(args.env_path.as_deref())?;

  // Initialize tracing after loading the environment
  logging::init()?;

  let address = SocketAddr::new(config.server.host, config.server.port);

  let router = build_router(AppState {
    config: Arc::new(config),
  });

  let tcp_listener = TcpListener::bind(address)
    .await
    .with_context(|| format!("Failed to bind to {address}"))?;

  tracing::info!(
    address = %tcp_listener.local_addr()?,
    "HTTP server listening"
  );

  axum::serve(tcp_listener, router)
    .with_graceful_shutdown(shutdown::shutdown_signal())
    .await?;

  tracing::info!("HTTP server stopped");

  Ok(())
}
