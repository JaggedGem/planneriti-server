use sqlx_core::migrate::Migrator;
use std::path::Path;

use super::{Database, DatabaseResult};

impl Database {
  pub async fn migrate(&self) -> DatabaseResult<()> {
    let migrator = Migrator::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations/postgres"))
      .await
      .map_err(sqlx::Error::from)?;
    migrator.run(&self.0).await.map_err(sqlx::Error::from)?;

    Ok(())
  }
}
