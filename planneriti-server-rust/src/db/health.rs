use std::time::Duration;

use crate::db::{Database, error::DatabaseResult};

impl Database {
  pub async fn health_check(&self) -> DatabaseResult<()> {
    // Includes acquisition and query time, even if the database accepts a
    // connection but stops answering. Liveness is independent of readiness.
    tokio::time::timeout(Duration::from_secs(2), async {
      match self {
        Self::Postgres(pool) => {
          sqlx::query("SELECT 1").execute(pool).await?;
        }
        Self::SQLite(pool) => {
          sqlx::query("SELECT 1").execute(pool).await?;
        }
      }
      Ok(())
    })
    .await
    .unwrap_or_else(|_| Err(sqlx::Error::PoolTimedOut.into()))
  }
}
