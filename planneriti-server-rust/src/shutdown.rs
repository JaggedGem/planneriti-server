use anyhow::{Context, Result};
use tokio::{
  signal,
  task::JoinHandle,
  time::{Duration, timeout},
};

use crate::db::Database;

pub async fn shutdown_signal() -> Result<()> {
  #[cfg(unix)]
  let mut terminate = signal::unix::signal(signal::unix::SignalKind::terminate())
    .context("Failed to install SIGTERM handler")?;
  #[cfg(unix)]
  let terminate = terminate.recv();
  #[cfg(not(unix))]
  let terminate = std::future::pending::<Option<()>>();

  tokio::select! {
    result = signal::ctrl_c() => result.context("Failed to listen for Ctrl+C")?,
    _ = terminate => {},
  }
  tracing::info!("Shutdown signal received");
  Ok(())
}

const DATABASE_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);

pub async fn close_database(database: &Database) -> Result<()> {
  tracing::info!("Closing database connection pool");
  timeout(DATABASE_SHUTDOWN_TIMEOUT, database.close())
    .await
    .context("Database pool shutdown timed out")?;
  tracing::info!("Database connection pool closed");
  Ok(())
}

pub async fn abort_cleanup(task: JoinHandle<()>) -> Result<()> {
  task.abort();
  match task.await {
    Err(error) if error.is_cancelled() => Ok(()),
    result => result.context("Admin session cleanup task failed"),
  }
}
