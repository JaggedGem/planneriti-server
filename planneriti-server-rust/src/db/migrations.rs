use sqlx::Sqlite;
use sqlx_core::migrate::Migrator;
use std::path::Path;

use super::{Database, DatabaseResult};

impl Database {
  pub async fn migrate(&self) -> DatabaseResult<()> {
    match self {
      Self::SQLite(pool) => {
        migrate_legacy_sqlite(pool).await?;
        let migrator =
          Migrator::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations/sqlite"))
            .await
            .map_err(sqlx::Error::from)?;
        migrator.run(pool).await.map_err(sqlx::Error::from)?;
      }
      Self::Postgres(pool) => {
        let migrator =
          Migrator::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations/postgres"))
            .await
            .map_err(sqlx::Error::from)?;
        migrator.run(pool).await.map_err(sqlx::Error::from)?;
      }
    }

    Ok(())
  }
}

async fn migrate_legacy_sqlite(pool: &sqlx::Pool<Sqlite>) -> DatabaseResult<()> {
  let mut transaction = pool.begin().await?;

  let has_recovery_column: bool = sqlx::query_scalar(
    "SELECT EXISTS(
       SELECT 1 FROM pragma_table_info('date_overrides')
       WHERE name = 'recover_from_date'
     )",
  )
  .fetch_one(&mut *transaction)
  .await?;

  if !has_recovery_column {
    let has_date_overrides: bool = sqlx::query_scalar(
      "SELECT EXISTS(
         SELECT 1 FROM sqlite_master
         WHERE type = 'table' AND name = 'date_overrides'
       )",
    )
    .fetch_one(&mut *transaction)
    .await?;

    if has_date_overrides {
      sqlx::query("ALTER TABLE date_overrides ADD COLUMN recover_from_date DATE")
        .execute(&mut *transaction)
        .await?;
    }
  }

  let schedule_periods_schema: Option<String> = sqlx::query_scalar(
    "SELECT sql FROM sqlite_master
     WHERE type = 'table' AND name = 'schedule_periods'",
  )
  .fetch_optional(&mut *transaction)
  .await?;

  if schedule_periods_schema
    .is_some_and(|schema| schema.to_ascii_lowercase().contains("check(number > 0)"))
  {
    sqlx::query(
      r#"
      CREATE TABLE schedule_periods_zero_based (
        id INTEGER PRIMARY KEY,
        schedule_id INTEGER NOT NULL
          REFERENCES default_schedule(id)
          ON DELETE CASCADE,
        number INTEGER NOT NULL,
        start_time TEXT NOT NULL,
        end_time TEXT NOT NULL,
        UNIQUE(schedule_id, number),
        CHECK(number >= 0),
        CHECK(start_time < end_time)
      )
      "#,
    )
    .execute(&mut *transaction)
    .await
    .ok();

    sqlx::query(
      r#"
      INSERT OR IGNORE INTO schedule_periods_zero_based
        (id, schedule_id, number, start_time, end_time)
      SELECT id, schedule_id, number - 1, start_time, end_time
      FROM schedule_periods
      "#,
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query("DROP TABLE schedule_periods")
      .execute(&mut *transaction)
      .await?;
    sqlx::query("ALTER TABLE schedule_periods_zero_based RENAME TO schedule_periods")
      .execute(&mut *transaction)
      .await?;
  }

  transaction.commit().await?;
  Ok(())
}
