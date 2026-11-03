use crate::db::{Database, error::DatabaseResult};

impl Database {
  pub async fn health_check(&self) -> DatabaseResult<()> {
    match self {
      Self::Postgres(pool) => {
        sqlx::query("SELECT 1").execute(pool).await?;
      }
      Self::SQLite(pool) => {
        sqlx::query("SELECT 1").execute(pool).await?;
      }
    }

    Ok(())
  }
}
