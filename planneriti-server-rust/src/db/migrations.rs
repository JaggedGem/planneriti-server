use sqlx::{Executor, Postgres, Sqlite};

use super::{Database, DatabaseResult};

const SQLITE_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS users (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  email VARCHAR(255) UNIQUE NOT NULL,
  password_hash VARCHAR(255) NOT NULL,
  encryption_salt VARCHAR(64) NOT NULL,
  encryption_nonce VARCHAR(64) NOT NULL,
  is_active BOOLEAN DEFAULT TRUE,
  is_verified BOOLEAN DEFAULT FALSE,
  verification_token VARCHAR(100),
  reset_token VARCHAR(100),
  reset_token_expires TIMESTAMP,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  last_login TIMESTAMP
);
CREATE TABLE IF NOT EXISTS user_encrypted_data (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  data_label VARCHAR(50) NOT NULL,
  encrypted_data TEXT NOT NULL,
  encryption_nonce VARCHAR(64) NOT NULL,
  encryption_salt VARCHAR(64) NOT NULL,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  UNIQUE(user_id, data_label)
);
CREATE TABLE IF NOT EXISTS date_overrides (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  date DATE NOT NULL,
  mode VARCHAR(32) NOT NULL,
  reason TEXT DEFAULT '',
  replace_weekday VARCHAR(16),
  recover_from_date DATE,
  group_id VARCHAR(64) DEFAULT '',
  group_name VARCHAR(128) DEFAULT '',
  is_active BOOLEAN DEFAULT TRUE,
  source VARCHAR(32) DEFAULT 'manual',
  updated_by VARCHAR(128) DEFAULT 'admin',
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  UNIQUE(date, group_id)
);
CREATE TABLE IF NOT EXISTS date_override_periods (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  override_id INTEGER REFERENCES date_overrides(id) ON DELETE CASCADE,
  period_index INTEGER NOT NULL,
  start_time VARCHAR(5) NOT NULL,
  end_time VARCHAR(5) NOT NULL,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);
CREATE TABLE IF NOT EXISTS date_override_removed_periods (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  override_id INTEGER REFERENCES date_overrides(id) ON DELETE CASCADE,
  period_index INTEGER NOT NULL,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  UNIQUE(override_id, period_index)
);
CREATE TABLE IF NOT EXISTS exam_thesis_documents (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  document_type VARCHAR(16) NOT NULL,
  academic_start INTEGER NOT NULL,
  academic_end INTEGER NOT NULL,
  semester VARCHAR(8) NOT NULL,
  exam_study_year INTEGER,
  source_url TEXT NOT NULL,
  filename VARCHAR(255) NOT NULL,
  etag TEXT,
  last_modified TEXT,
  payload_json TEXT NOT NULL,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);
CREATE TABLE IF NOT EXISTS default_schedule (
  id INTEGER PRIMARY KEY CHECK (id = 1),

  import_id TEXT NOT NULL,
  published_at TEXT NOT NULL,
  last_checked_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS schedule_periods (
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
);
"#;

const POSTGRES_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS users (
  id SERIAL PRIMARY KEY,
  email VARCHAR(255) UNIQUE NOT NULL,
  password_hash VARCHAR(255) NOT NULL,
  encryption_salt VARCHAR(64) NOT NULL,
  encryption_nonce VARCHAR(64) NOT NULL,
  is_active BOOLEAN DEFAULT TRUE,
  is_verified BOOLEAN DEFAULT FALSE,
  verification_token VARCHAR(100),
  reset_token VARCHAR(100),
  reset_token_expires TIMESTAMP,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  last_login TIMESTAMP
);
CREATE TABLE IF NOT EXISTS user_encrypted_data (
  id SERIAL PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  data_label VARCHAR(50) NOT NULL,
  encrypted_data TEXT NOT NULL,
  encryption_nonce VARCHAR(64) NOT NULL,
  encryption_salt VARCHAR(64) NOT NULL,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  UNIQUE(user_id, data_label)
);
CREATE TABLE IF NOT EXISTS date_overrides (
  id SERIAL PRIMARY KEY,
  date DATE NOT NULL,
  mode VARCHAR(32) NOT NULL,
  reason TEXT DEFAULT '',
  replace_weekday VARCHAR(16),
  recover_from_date DATE,
  group_id VARCHAR(64) DEFAULT '',
  group_name VARCHAR(128) DEFAULT '',
  is_active BOOLEAN DEFAULT TRUE,
  source VARCHAR(32) DEFAULT 'manual',
  updated_by VARCHAR(128) DEFAULT 'admin',
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  UNIQUE(date, group_id)
);
CREATE TABLE IF NOT EXISTS date_override_periods (
  id SERIAL PRIMARY KEY,
  override_id INTEGER REFERENCES date_overrides(id) ON DELETE CASCADE,
  period_index INTEGER NOT NULL,
  start_time VARCHAR(5) NOT NULL,
  end_time VARCHAR(5) NOT NULL,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);
CREATE TABLE IF NOT EXISTS date_override_removed_periods (
  id SERIAL PRIMARY KEY,
  override_id INTEGER REFERENCES date_overrides(id) ON DELETE CASCADE,
  period_index INTEGER NOT NULL,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  UNIQUE(override_id, period_index)
);
CREATE TABLE IF NOT EXISTS exam_thesis_documents (
  id SERIAL PRIMARY KEY,
  document_type VARCHAR(16) NOT NULL,
  academic_start INTEGER NOT NULL,
  academic_end INTEGER NOT NULL,
  semester VARCHAR(8) NOT NULL,
  exam_study_year INTEGER,
  source_url TEXT NOT NULL,
  filename VARCHAR(255) NOT NULL,
  etag TEXT,
  last_modified TEXT,
  payload_json TEXT NOT NULL,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);
CREATE TABLE IF NOT EXISTS default_schedule (
  id SMALLINT PRIMARY KEY CHECK (id = 1),

  import_id TEXT NOT NULL,
  published_at TIMESTAMPTZ NOT NULL,
  last_checked_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE IF NOT EXISTS schedule_periods (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,

  schedule_id SMALLINT NOT NULL
    REFERENCES default_schedule(id)
    ON DELETE CASCADE,

  number SMALLINT NOT NULL,
  start_time TIME NOT NULL,
  end_time TIME NOT NULL,

  UNIQUE(schedule_id, number),

  CHECK(number >= 0),
  CHECK(start_time < end_time)
);

CREATE INDEX IF NOT EXISTS idx_schedule_periods_schedule_id
ON schedule_periods(schedule_id);
"#;

impl Database {
  /// Create or upgrade the application schema without changing existing data.
  pub async fn migrate(&self) -> DatabaseResult<()> {
    match self {
      Self::SQLite(pool) => migrate_sqlite(pool).await?,
      Self::Postgres(pool) => migrate_postgres(pool).await?,
    }

    Ok(())
  }
}

async fn migrate_sqlite(pool: &sqlx::Pool<Sqlite>) -> DatabaseResult<()> {
  let mut transaction = pool.begin().await?;
  transaction.execute(SQLITE_SCHEMA).await?;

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
    .await?;
    sqlx::query(
      r#"
      INSERT INTO schedule_periods_zero_based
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

  let has_recovery_column: bool = sqlx::query_scalar(
    "SELECT EXISTS(
       SELECT 1 FROM pragma_table_info('date_overrides')
       WHERE name = 'recover_from_date'
     )",
  )
  .fetch_one(&mut *transaction)
  .await?;

  if !has_recovery_column {
    sqlx::query("ALTER TABLE date_overrides ADD COLUMN recover_from_date DATE")
      .execute(&mut *transaction)
      .await?;
  }

  transaction.commit().await?;
  Ok(())
}

async fn migrate_postgres(pool: &sqlx::Pool<Postgres>) -> DatabaseResult<()> {
  let mut transaction = pool.begin().await?;
  transaction.execute(POSTGRES_SCHEMA).await?;

  let number_constraint: Option<String> = sqlx::query_scalar(
    "SELECT pg_get_constraintdef(oid)
     FROM pg_constraint
     WHERE conrelid = 'schedule_periods'::regclass
       AND conname = 'schedule_periods_number_check'",
  )
  .fetch_optional(&mut *transaction)
  .await?;

  if number_constraint
    .is_some_and(|constraint| constraint.to_ascii_lowercase().contains("number > 0"))
  {
    sqlx::query("ALTER TABLE schedule_periods DROP CONSTRAINT schedule_periods_number_check")
      .execute(&mut *transaction)
      .await?;
    sqlx::query("UPDATE schedule_periods SET number = number - 1")
      .execute(&mut *transaction)
      .await?;
    sqlx::query(
      "ALTER TABLE schedule_periods
       ADD CONSTRAINT schedule_periods_number_check CHECK (number >= 0)",
    )
    .execute(&mut *transaction)
    .await?;
  }

  let has_recovery_column: bool = sqlx::query_scalar(
    "SELECT EXISTS(
       SELECT 1
       FROM information_schema.columns
       WHERE table_schema = current_schema()
         AND table_name = 'date_overrides'
         AND column_name = 'recover_from_date'
     )",
  )
  .fetch_one(&mut *transaction)
  .await?;

  if !has_recovery_column {
    sqlx::query("ALTER TABLE date_overrides ADD COLUMN recover_from_date DATE")
      .execute(&mut *transaction)
      .await?;
  }

  transaction.commit().await?;
  Ok(())
}
