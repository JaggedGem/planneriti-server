use sqlx::migrate::Migrator;

use super::{Database, DatabaseResult};

static MIGRATOR: Migrator = sqlx::migrate!();

impl Database {
  pub async fn migrate(&self) -> DatabaseResult<()> {
    MIGRATOR.run(&self.0).await.map_err(sqlx::Error::from)?;
    Ok(())
  }
}
