use tokio::{
  signal,
  time::{Duration, timeout},
};

use crate::db::Database;

pub async fn shutdown_signal() {
  let ctrl_c = async {
    signal::ctrl_c().await.expect("Failed to listen for Ctrl+C");
  };

  #[cfg(unix)]
  let terminate = async {
    signal::unix::signal(signal::unix::SignalKind::terminate())
      .expect("Failed to install SIGTERM handler")
      .recv()
      .await;
  };

  #[cfg(not(unix))]
  let terminate = std::future::pending::<()>();

  tokio::select! {
    _ = ctrl_c => {},
    _ = terminate => {},
  }

  tracing::info!("Shutdown signal received");
}

const DATABASE_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);

pub async fn close_database(database: &Database) {
  tracing::info!("Closing database connection pool");

  match timeout(DATABASE_SHUTDOWN_TIMEOUT, database.close()).await {
    Ok(()) => {
      tracing::info!("Database connection pool closed");
    }

    Err(_) => {
      tracing::warn!("Database pool shutdown timed out");
    }
  }
}
