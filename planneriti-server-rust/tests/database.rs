mod common;

use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use planneriti_server_rust::{
  config::{DatabaseConfig, PoolConfig, PostgresTls},
  db::{
    ConstraintKind, Database, DatabaseError, DatabaseTransaction,
    models::schedule::ScheduleSyncStateRow,
    repositories::{
      default_schedule::ScheduleRepository,
      document::{ExamThesisDocumentsRepository, HistoricDocumentInput},
      encrypted_data::EncryptedDataRepository,
      schedule::DateOverrideRepository,
      user::UserRepository,
    },
  },
  domain::schedule::period::SchedulePeriod,
};
use pretty_assertions::assert_eq;
use sqlx::Executor;

#[tokio::test]
async fn sqlite_migrations_create_all_application_tables() {
  let directory = tempfile::tempdir().unwrap();
  let config = DatabaseConfig::Sqlite {
    path: directory.path().join("test.db"),
    pool: PoolConfig::default(),
  };
  let database = Database::connect(&config, true).await.unwrap();

  database.migrate().await.unwrap();
  database.migrate().await.unwrap();

  let Database::SQLite(pool) = &database else {
    unreachable!()
  };
  let tables: Vec<String> = sqlx::query_scalar(
    "SELECT name FROM sqlite_master
     WHERE type = 'table'
       AND name NOT LIKE 'sqlite_%'
       AND name != '_sqlx_migrations'
     ORDER BY name",
  )
  .fetch_all(pool)
  .await
  .unwrap();

  assert_eq!(
    tables,
    vec![
      "admin_sessions",
      "date_override_periods",
      "date_override_removed_periods",
      "date_overrides",
      "default_schedule",
      "exam_thesis_documents",
      "schedule_periods",
      "user_encrypted_data",
      "users",
    ]
  );
  database.close().await;
}

#[tokio::test]
async fn sqlite_migration_converts_schedule_period_numbers_to_zero_based() {
  let directory = tempfile::tempdir().unwrap();
  let config = DatabaseConfig::Sqlite {
    path: directory.path().join("test.db"),
    pool: PoolConfig::default(),
  };
  let database = Database::connect(&config, true).await.unwrap();

  let Database::SQLite(pool) = &database else {
    unreachable!()
  };

  sqlx::query(
    "CREATE TABLE default_schedule (
       id INTEGER PRIMARY KEY CHECK (id = 1),
       import_id TEXT NOT NULL,
       published_at TEXT NOT NULL,
       last_checked_at TEXT NOT NULL
     )",
  )
  .execute(pool)
  .await
  .unwrap();
  sqlx::query(
    "CREATE TABLE schedule_periods (
       id INTEGER PRIMARY KEY,
       schedule_id INTEGER NOT NULL REFERENCES default_schedule(id) ON DELETE CASCADE,
       number INTEGER NOT NULL,
       start_time TEXT NOT NULL,
       end_time TEXT NOT NULL,
       UNIQUE(schedule_id, number),
       CHECK(number > 0),
       CHECK(start_time < end_time)
     )",
  )
  .execute(pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO default_schedule (id, import_id, published_at, last_checked_at)
     VALUES (1, 'test', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
  )
  .execute(pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO schedule_periods
       (schedule_id, number, start_time, end_time)
     VALUES (1, 1, '08:00:00', '09:20:00')",
  )
  .execute(pool)
  .await
  .unwrap();

  database.migrate().await.unwrap();
  database.migrate().await.unwrap();

  let number: i16 = sqlx::query_scalar("SELECT number FROM schedule_periods WHERE schedule_id = 1")
    .fetch_one(pool)
    .await
    .unwrap();
  assert_eq!(number, 0);
  database.close().await;
}

#[tokio::test]
async fn sqlite_migration_adds_the_legacy_recovery_column() {
  let directory = tempfile::tempdir().unwrap();
  let config = DatabaseConfig::Sqlite {
    path: directory.path().join("test.db"),
    pool: PoolConfig::default(),
  };
  let database = Database::connect(&config, true).await.unwrap();
  let Database::SQLite(pool) = &database else {
    unreachable!()
  };

  sqlx::query(
    "CREATE TABLE date_overrides (
       id INTEGER PRIMARY KEY AUTOINCREMENT,
       date DATE NOT NULL,
       mode VARCHAR(32) NOT NULL,
       reason TEXT DEFAULT '',
       replace_weekday VARCHAR(16),
       group_id VARCHAR(64) DEFAULT '',
       group_name VARCHAR(128) DEFAULT '',
       is_active BOOLEAN DEFAULT TRUE,
       source VARCHAR(32) DEFAULT 'manual',
       updated_by VARCHAR(128) DEFAULT 'admin',
       created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
       updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
       UNIQUE(date, group_id)
     )",
  )
  .execute(pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO date_overrides (date, mode, reason) VALUES ('2025-12-17', 'replace', 'legacy')",
  )
  .execute(pool)
  .await
  .unwrap();

  database.migrate().await.unwrap();
  database.migrate().await.unwrap();

  let columns: Vec<String> =
    sqlx::query_scalar("SELECT name FROM pragma_table_info('date_overrides')")
      .fetch_all(pool)
      .await
      .unwrap();
  assert!(columns.iter().any(|column| column == "recover_from_date"));
  let reason: String =
    sqlx::query_scalar("SELECT reason FROM date_overrides WHERE date = '2025-12-17'")
      .fetch_one(pool)
      .await
      .unwrap();
  assert_eq!(reason, "legacy");
  database.close().await;
}

#[tokio::test]
async fn sqlite_creation_is_explicit_and_existing_data_is_unchanged() {
  let directory = tempfile::tempdir().unwrap();
  let path = directory.path().join("test.db");
  let config = DatabaseConfig::Sqlite {
    path: path.clone(),
    pool: PoolConfig::default(),
  };
  assert!(Database::connect(&config, false).await.is_err());
  assert!(!path.exists());
  let database = Database::connect(&config, true).await.unwrap();
  let Database::SQLite(pool) = &database else {
    unreachable!()
  };
  let tables: i64 = sqlx::query_scalar("SELECT count(*) FROM sqlite_master WHERE type='table'")
    .fetch_one(pool)
    .await
    .unwrap();
  assert_eq!(tables, 0, "Connecting must not perform schema migrations");
  sqlx::raw_sql(include_str!(
    "../../python-implementation/tests/fixtures/sanitized_dev.sql"
  ))
  .execute(pool)
  .await
  .unwrap();
  database.close().await;
  let database = Database::connect(&config, false).await.unwrap();
  let Database::SQLite(pool) = &database else {
    unreachable!()
  };
  let email: String = sqlx::query_scalar("SELECT email FROM users")
    .fetch_one(pool)
    .await
    .unwrap();
  assert_eq!(email, "fixture@example.invalid");
  // Check foreign keys on two separate pooled connections, not just the first.
  let mut first = pool.acquire().await.unwrap();
  let mut second = pool.acquire().await.unwrap();
  for connection in [&mut first, &mut second] {
    let enabled: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
      .fetch_one(&mut **connection)
      .await
      .unwrap();
    assert_eq!(enabled, 1);
  }

  drop(first);
  drop(second);
  sqlx::query("DELETE FROM date_overrides")
    .execute(pool)
    .await
    .unwrap();
  let children: i64 = sqlx::query_scalar("SELECT count(*) FROM date_override_removed_periods")
    .fetch_one(pool)
    .await
    .unwrap();
  assert_eq!(children, 0);
  database.close().await;
}

#[tokio::test]
async fn sqlite_repositories_read_and_write_fixture_models() {
  let directory = tempfile::tempdir().unwrap();
  let path = directory.path().join("repositories.db");
  let config = DatabaseConfig::Sqlite {
    path,
    pool: PoolConfig {
      max_connections: 1,
      ..Default::default()
    },
  };
  let database = Database::connect(&config, true).await.unwrap();
  let Database::SQLite(pool) = &database else {
    unreachable!()
  };
  sqlx::raw_sql(include_str!(
    "../../python-implementation/tests/fixtures/sanitized_dev.sql"
  ))
  .execute(pool)
  .await
  .unwrap();

  let user = database
    .get_user_by_email("fixture@example.invalid")
    .await
    .unwrap()
    .unwrap();
  assert_eq!(user.id, 1);
  assert_eq!(user.is_verified, Some(true));

  sqlx::query(
    "UPDATE date_overrides SET mode = 'replace', source = 'manual' WHERE date = '2025-12-17'",
  )
  .execute(pool)
  .await
  .unwrap();

  let override_row = database
    .find_date_override(NaiveDate::from_ymd_opt(2025, 12, 17).unwrap())
    .await
    .unwrap()
    .unwrap();
  let removed = database
    .list_period_removals_by_date_override_id(override_row.id.0)
    .await
    .unwrap();
  assert_eq!(removed.iter().map(|row| row.0).collect::<Vec<_>>(), [4]);

  sqlx::query(
    "INSERT INTO date_overrides (date, mode, reason, is_active)
     VALUES ('2025-12-18', 'replace', 'active override', TRUE)",
  )
  .execute(pool)
  .await
  .unwrap();
  let exact = database
    .find_date_override(NaiveDate::from_ymd_opt(2025, 12, 18).unwrap())
    .await
    .unwrap()
    .unwrap();
  assert_eq!(exact.reason, "active override");
  assert!(exact.is_active);

  let id = database
    .insert_encrypted_data(user.id, "test", "ciphertext", "nonce", "salt")
    .await
    .unwrap();
  let encrypted = database
    .get_encrypted_data_by_user_and_label(user.id, "test")
    .await
    .unwrap()
    .unwrap();
  assert_eq!(encrypted.id, id);
  assert_eq!(encrypted.encrypted_data, "ciphertext");
  assert_eq!(
    database
      .delete_encrypted_data(user.id, "test")
      .await
      .unwrap(),
    1
  );

  let document = database
    .find_latest_historic_document("thesis", 2025, 2026, "sem2", None)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(document.exam_study_year, None);
  assert_eq!(document.filename, "fixture-thesis.pdf");

  let document_id = database
    .upsert_historic_document(&HistoricDocumentInput {
      document_type: "thesis",
      academic_start: 2025,
      academic_end: 2026,
      semester: "sem2",
      exam_study_year: None,
      source_url: "https://example.invalid/updated.pdf",
      filename: "updated.pdf",
      etag: Some("etag"),
      last_modified: None,
      payload_json: r#"{"events":[]}"#,
    })
    .await
    .unwrap();
  assert_eq!(document_id, document.id);
  let updated = database
    .get_document_by_id(document_id)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(updated.filename, "updated.pdf");
  assert_eq!(
    database.delete_document_by_id(document_id).await.unwrap(),
    1
  );
  database.close().await;
}

#[tokio::test]
async fn sqlite_schedule_refresh_updates_last_checked_without_rewriting_periods() {
  let state = common::state().await;
  state.database.migrate().await.unwrap();
  let Database::SQLite(pool) = &state.database else {
    unreachable!()
  };
  let initial = Utc::now() - Duration::minutes(5);
  sqlx::query(
    "INSERT INTO default_schedule (id, import_id, published_at, last_checked_at)
     VALUES (1, 'same-import', ?, ?)",
  )
  .bind(initial)
  .bind(initial)
  .execute(pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO schedule_periods (schedule_id, number, start_time, end_time)
     VALUES (1, 0, '08:00:00', '08:45:00')",
  )
  .execute(pool)
  .await
  .unwrap();

  let refreshed = Utc::now();
  state.database.touch_sync_state(refreshed).await.unwrap();

  let last_checked_at: chrono::DateTime<Utc> =
    sqlx::query_scalar("SELECT last_checked_at FROM default_schedule WHERE id = 1")
      .fetch_one(pool)
      .await
      .unwrap();
  let period_count: i64 = sqlx::query_scalar("SELECT count(*) FROM schedule_periods")
    .fetch_one(pool)
    .await
    .unwrap();
  assert!(last_checked_at >= refreshed);
  assert_eq!(period_count, 1);
  state.database.close().await;
}

async fn insert(transaction: &mut DatabaseTransaction, value: &str) -> Result<(), sqlx::Error> {
  match transaction {
    DatabaseTransaction::SQLite(tx) => {
      sqlx::query("INSERT INTO test_values (value) VALUES (?)")
        .bind(value)
        .execute(&mut **tx)
        .await?;
    }
    DatabaseTransaction::Postgres(tx) => {
      sqlx::query("INSERT INTO test_values (value) VALUES ($1)")
        .bind(value)
        .execute(&mut **tx)
        .await?;
    }
  }
  Ok(())
}

async fn transaction_contract(database: &Database) {
  match database {
    Database::SQLite(pool) => {
      pool
        .execute("CREATE TABLE test_values (value TEXT UNIQUE NOT NULL CHECK(length(value)>0))")
        .await
        .unwrap();
    }
    Database::Postgres(pool) => {
      pool
        .execute(
          "CREATE TEMP TABLE test_values (value TEXT UNIQUE NOT NULL CHECK(length(value)>0))",
        )
        .await
        .unwrap();
    }
  }
  let mut committed = database.begin().await.unwrap();
  insert(&mut committed, "committed").await.unwrap();
  committed.commit().await.unwrap();
  let mut rolled_back = database.begin().await.unwrap();
  insert(&mut rolled_back, "rolled_back").await.unwrap();
  rolled_back.rollback().await.unwrap();
  let mut dropped = database.begin().await.unwrap();
  insert(&mut dropped, "dropped").await.unwrap();
  drop(dropped);
  // Failure after a successful write must roll back the entire unit of work.
  let mut failed = database.begin().await.unwrap();
  insert(&mut failed, "partial").await.unwrap();
  let error: DatabaseError = insert(&mut failed, "committed").await.unwrap_err().into();
  assert!(matches!(
    error,
    DatabaseError::Constraint {
      kind: ConstraintKind::Unique,
      ..
    }
  ));
  failed.rollback().await.unwrap();
  let values: Vec<String> = match database {
    Database::SQLite(pool) => sqlx::query_scalar("SELECT value FROM test_values")
      .fetch_all(pool)
      .await
      .unwrap(),
    Database::Postgres(pool) => sqlx::query_scalar("SELECT value FROM test_values")
      .fetch_all(pool)
      .await
      .unwrap(),
  };
  assert_eq!(values, ["committed"]);
  let mut check = database.begin().await.unwrap();
  let error: DatabaseError = insert(&mut check, "").await.unwrap_err().into();
  assert!(matches!(
    error,
    DatabaseError::Constraint {
      kind: ConstraintKind::Check,
      ..
    }
  ));
  check.rollback().await.unwrap();
}

#[tokio::test]
async fn sqlite_transactions_commit_rollback_and_classify_constraints() {
  let state = common::state().await;
  transaction_contract(&state.database).await;
  let Database::SQLite(pool) = &state.database else {
    unreachable!()
  };
  pool
    .execute("CREATE TABLE child (value TEXT REFERENCES test_values(value))")
    .await
    .unwrap();
  let error: DatabaseError = sqlx::query("INSERT INTO child VALUES ('absent')")
    .execute(pool)
    .await
    .unwrap_err()
    .into();
  assert!(matches!(
    error,
    DatabaseError::Constraint {
      kind: ConstraintKind::ForeignKey,
      ..
    }
  ));
  state.database.close().await;
}

#[tokio::test]
async fn exhausted_and_closed_pools_fail_with_typed_errors() {
  let state = common::state().await;
  let Database::SQLite(pool) = &state.database else {
    unreachable!()
  };
  let held = pool.acquire().await.unwrap();
  // Readiness has its own short deadline, independent of the longer acquisition timeout.
  assert!(matches!(
    state.database.health_check().await,
    Err(DatabaseError::Timeout { .. })
  ));
  drop(held);
  assert!(state.database.health_check().await.is_ok());
  state.database.close().await;
  assert!(matches!(
    state.database.health_check().await,
    Err(DatabaseError::Unavailable { .. })
  ));
  assert!(matches!(
    state.database.begin().await,
    Err(DatabaseError::Unavailable { .. })
  ));
}

#[tokio::test]
async fn invalid_pool_options_return_an_error_instead_of_panicking() {
  let config = DatabaseConfig::Sqlite {
    path: ":memory:".into(),
    pool: PoolConfig {
      max_connections: 0,
      ..Default::default()
    },
  };
  assert!(matches!(
    Database::connect(&config, true).await,
    Err(DatabaseError::InvalidConfiguration)
  ));
}

fn postgres_config(tls: PostgresTls) -> DatabaseConfig {
  DatabaseConfig::Postgres {
    host: "127.0.0.1".into(),
    port: std::env::var("TEST_POSTGRES_PORT")
      .unwrap_or_else(|_| "55432".into())
      .parse()
      .unwrap(),
    name: "planneriti_test".into(),
    user: "planneriti_test".into(),
    password: "disposable-test-password".into(),
    tls,
    root_cert: None,
    pool: PoolConfig {
      max_connections: 1,
      acquire_timeout_secs: 1,
      statement_timeout_secs: 1,
      ..Default::default()
    },
  }
}

#[tokio::test]
#[ignore = "requires disposable loopback PostgreSQL; see docs/production-hardening.md"]
async fn postgres_connection_transactions_and_statement_deadline() {
  let database = Database::connect(&postgres_config(PostgresTls::Disable), false)
    .await
    .unwrap();
  assert!(database.health_check().await.is_ok());
  transaction_contract(&database).await;
  let Database::Postgres(pool) = &database else {
    unreachable!()
  };
  pool
    .execute("CREATE TEMP TABLE child (value TEXT REFERENCES test_values(value))")
    .await
    .unwrap();
  let error: DatabaseError = sqlx::query("INSERT INTO child VALUES ('absent')")
    .execute(pool)
    .await
    .unwrap_err()
    .into();
  assert!(matches!(
    error,
    DatabaseError::Constraint {
      kind: ConstraintKind::ForeignKey,
      ..
    }
  ));
  let error = sqlx::query("SELECT pg_sleep(10)")
    .execute(pool)
    .await
    .unwrap_err();
  assert_eq!(
    error.as_database_error().unwrap().code().as_deref(),
    Some("57014")
  );
  assert!(matches!(
    DatabaseError::from(error),
    DatabaseError::Timeout { .. }
  ));
  assert!(
    database.health_check().await.is_ok(),
    "A cancelled statement must not poison the pool"
  );
  database.close().await;
}

#[tokio::test]
#[ignore = "requires disposable loopback PostgreSQL without TLS"]
async fn postgres_verified_tls_never_falls_back_to_plaintext() {
  assert!(
    Database::connect(&postgres_config(PostgresTls::VerifyFull), false)
      .await
      .is_err()
  );
}

async fn insert_override(
  pool: &sqlx::SqlitePool,
  date: &str,
  mode: &str,
  reason: &str,
  source: &str,
  is_active: bool,
) -> i64 {
  sqlx::query_scalar(
    "INSERT INTO date_overrides (date, mode, reason, source, is_active)
     VALUES (?, ?, ?, ?, ?) RETURNING id",
  )
  .bind(date)
  .bind(mode)
  .bind(reason)
  .bind(source)
  .bind(is_active)
  .fetch_one(pool)
  .await
  .unwrap()
}

fn schedule_period(id: u16, start: (u32, u32), end: (u32, u32)) -> SchedulePeriod {
  SchedulePeriod::new(
    id,
    NaiveTime::from_hms_opt(start.0, start.1, 0).unwrap(),
    NaiveTime::from_hms_opt(end.0, end.1, 0).unwrap(),
  )
  .unwrap()
}

#[tokio::test]
async fn user_repository_reads_and_updates_tokens_and_login_state() {
  let state = common::state().await;
  let Database::SQLite(pool) = &state.database else {
    unreachable!()
  };
  let id: i64 = sqlx::query_scalar(
    "INSERT INTO users (email, password_hash, encryption_salt, encryption_nonce)
     VALUES ('roundtrip@example.invalid', 'hash', 'salt', 'nonce') RETURNING id",
  )
  .fetch_one(pool)
  .await
  .unwrap();

  let user = state
    .database
    .get_user_by_email("roundtrip@example.invalid")
    .await
    .unwrap()
    .unwrap();
  assert_eq!(user.id, id);
  assert_eq!(user.password_hash, "hash");
  assert!(
    state
      .database
      .get_user_by_email("absent")
      .await
      .unwrap()
      .is_none()
  );
  assert_eq!(
    state.database.get_user_by_id(id).await.unwrap().unwrap().id,
    id
  );
  assert!(
    state
      .database
      .get_user_by_id(id + 1)
      .await
      .unwrap()
      .is_none()
  );
  assert!(
    state
      .database
      .get_user_by_reset_token("absent")
      .await
      .unwrap()
      .is_none()
  );
  assert!(
    state
      .database
      .get_user_by_verification_token("absent")
      .await
      .unwrap()
      .is_none()
  );

  assert_eq!(state.database.update_last_login(id).await.unwrap(), 1);
  assert!(
    state
      .database
      .get_user_by_id(id)
      .await
      .unwrap()
      .unwrap()
      .last_login
      .is_some()
  );
  assert_eq!(state.database.update_last_login(id + 1).await.unwrap(), 0);

  assert_eq!(
    state
      .database
      .set_verification_token(id, Some("verify-token"))
      .await
      .unwrap(),
    1
  );
  let verified = state
    .database
    .get_user_by_verification_token("verify-token")
    .await
    .unwrap()
    .unwrap();
  assert_eq!(verified.id, id);
  assert_eq!(verified.is_verified, Some(false));

  assert_eq!(
    state
      .database
      .set_verification_token(id, None)
      .await
      .unwrap(),
    1
  );
  let verified = state.database.get_user_by_id(id).await.unwrap().unwrap();
  assert_eq!(verified.verification_token, None);
  assert_eq!(verified.is_verified, Some(true));

  let expires = (Utc::now() + Duration::hours(1)).naive_utc();
  assert_eq!(
    state
      .database
      .set_reset_token(id, Some("reset-token"), Some(expires))
      .await
      .unwrap(),
    1
  );
  let reset = state
    .database
    .get_user_by_reset_token("reset-token")
    .await
    .unwrap()
    .unwrap();
  assert_eq!(reset.id, id);
  assert_eq!(reset.reset_token_expires, Some(expires));

  assert_eq!(
    state
      .database
      .set_reset_token(id, None, None)
      .await
      .unwrap(),
    1
  );
  let reset = state.database.get_user_by_id(id).await.unwrap().unwrap();
  assert_eq!(reset.reset_token, None);
  assert_eq!(reset.reset_token_expires, None);

  state
    .database
    .insert_encrypted_data(id, "data", "ciphertext", "nonce", "salt")
    .await
    .unwrap();
  assert_eq!(state.database.delete_user(id).await.unwrap(), 1);
  assert!(state.database.get_user_by_id(id).await.unwrap().is_none());
  assert_eq!(state.database.delete_user(id).await.unwrap(), 0);
  let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM user_encrypted_data")
    .fetch_one(pool)
    .await
    .unwrap();
  assert_eq!(remaining, 0);
  state.database.close().await;
}

#[tokio::test]
async fn date_override_repository_lists_filters_and_maps_rows() {
  let state = common::state().await;
  let Database::SQLite(pool) = &state.database else {
    unreachable!()
  };
  let first = insert_override(pool, "2026-01-01", "empty", "New year", "import", true).await;
  let second = insert_override(pool, "2026-01-02", "modify", "Exam", "manual", true).await;
  let third = insert_override(pool, "2026-01-03", "replace", "Inactive", "ocr", false).await;
  sqlx::query(
    "INSERT INTO date_override_periods (override_id, period_index, start_time, end_time)
     VALUES (?, 2, '10:00', '11:20'), (?, 0, '08:15', '09:35')",
  )
  .bind(second)
  .bind(second)
  .execute(pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO date_override_removed_periods (override_id, period_index) VALUES (?, 1)",
  )
  .bind(second)
  .execute(pool)
  .await
  .unwrap();

  let overrides = state.database.list_date_overrides().await.unwrap();
  assert_eq!(
    overrides.iter().map(|row| row.id.0).collect::<Vec<_>>(),
    [first, second, third]
  );
  assert!(matches!(
    overrides[0].mode,
    planneriti_server_rust::domain::schedule::period::OverrideMode::Empty
  ));
  assert!(matches!(
    overrides[0].source,
    planneriti_server_rust::domain::schedule::period::OverrideSource::Import
  ));
  assert!(matches!(
    overrides[1].mode,
    planneriti_server_rust::domain::schedule::period::OverrideMode::Modify
  ));
  assert!(matches!(
    overrides[2].source,
    planneriti_server_rust::domain::schedule::period::OverrideSource::Ocr
  ));
  assert!(!overrides[2].is_active);

  let periods = state
    .database
    .list_period_overrides_by_date_override_id(second)
    .await
    .unwrap();
  assert_eq!(
    periods.iter().map(|period| period.id.0).collect::<Vec<_>>(),
    [0, 2]
  );
  assert_eq!(
    periods[0].start_time,
    NaiveTime::from_hms_opt(8, 15, 0).unwrap()
  );
  assert_eq!(
    periods[1].end_time,
    NaiveTime::from_hms_opt(11, 20, 0).unwrap()
  );
  assert_eq!(
    state
      .database
      .list_period_removals_by_date_override_id(second)
      .await
      .unwrap()
      .iter()
      .map(|period| period.0)
      .collect::<Vec<_>>(),
    [1]
  );

  let january_first = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
  let january_second = NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
  let january_third = NaiveDate::from_ymd_opt(2026, 1, 3).unwrap();
  assert_eq!(
    state
      .database
      .list_date_overrides_for_period_paged(None, None)
      .await
      .unwrap()
      .len(),
    3
  );
  assert_eq!(
    state
      .database
      .list_date_overrides_for_period_paged(Some(january_second), None)
      .await
      .unwrap()
      .len(),
    2
  );
  assert_eq!(
    state
      .database
      .list_date_overrides_for_period_paged(None, Some(january_first))
      .await
      .unwrap()
      .len(),
    1
  );
  assert_eq!(
    state
      .database
      .list_date_overrides_for_period_paged(Some(january_third), Some(january_third))
      .await
      .unwrap()
      .len(),
    1
  );
  assert!(
    state
      .database
      .list_date_overrides_for_period_paged(Some(january_third), Some(january_first))
      .await
      .unwrap()
      .is_empty()
  );

  assert!(
    state
      .database
      .find_date_override(january_third)
      .await
      .unwrap()
      .is_none()
  );
  let found = state
    .database
    .find_date_override(january_second)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(found.id.0, second);
  assert_eq!(found.reason, "Exam");

  state.database.close().await;
}

#[tokio::test]
async fn date_override_repository_rejects_invalid_database_values() {
  let state = common::state().await;
  let Database::SQLite(pool) = &state.database else {
    unreachable!()
  };
  insert_override(pool, "2026-02-01", "unknown", "", "manual", true).await;
  assert!(matches!(
    state.database.list_date_overrides().await,
    Err(DatabaseError::Domain(_))
  ));
  assert!(matches!(
    state
      .database
      .find_date_override(NaiveDate::from_ymd_opt(2026, 2, 1).unwrap())
      .await,
    Err(DatabaseError::Domain(_))
  ));

  let valid = insert_override(pool, "2026-02-02", "modify", "", "manual", true).await;
  sqlx::query(
    "INSERT INTO date_override_periods (override_id, period_index, start_time, end_time)
     VALUES (?, -1, '08:00', '09:20')",
  )
  .bind(valid)
  .execute(pool)
  .await
  .unwrap();
  assert!(matches!(
    state
      .database
      .list_period_overrides_by_date_override_id(valid)
      .await,
    Err(DatabaseError::Domain(_))
  ));
  sqlx::query(
    "INSERT INTO date_override_removed_periods (override_id, period_index) VALUES (?, -1)",
  )
  .bind(valid)
  .execute(pool)
  .await
  .unwrap();
  assert!(matches!(
    state
      .database
      .list_period_removals_by_date_override_id(valid)
      .await,
    Err(DatabaseError::Domain(_))
  ));
  state.database.close().await;
}

#[tokio::test]
async fn encrypted_data_repository_supports_all_lookup_and_update_paths() {
  let state = common::state().await;
  let Database::SQLite(pool) = &state.database else {
    unreachable!()
  };
  let user_id: i64 = sqlx::query_scalar(
    "INSERT INTO users (email, password_hash, encryption_salt, encryption_nonce)
     VALUES ('crypto@example.invalid', 'hash', 'salt', 'nonce') RETURNING id",
  )
  .fetch_one(pool)
  .await
  .unwrap();
  let other_user: i64 = sqlx::query_scalar(
    "INSERT INTO users (email, password_hash, encryption_salt, encryption_nonce)
     VALUES ('other@example.invalid', 'hash', 'salt', 'nonce') RETURNING id",
  )
  .fetch_one(pool)
  .await
  .unwrap();

  let first = state
    .database
    .insert_encrypted_data(user_id, "first", "ciphertext", "nonce", "salt")
    .await
    .unwrap();
  let second = state
    .database
    .insert_encrypted_data(user_id, "second", "ciphertext-2", "nonce-2", "salt-2")
    .await
    .unwrap();
  sqlx::query("UPDATE user_encrypted_data SET created_at = ? WHERE id = ?")
    .bind(NaiveDateTime::parse_from_str("2026-01-01 00:00:00", "%Y-%m-%d %H:%M:%S").unwrap())
    .bind(first)
    .execute(pool)
    .await
    .unwrap();
  sqlx::query("UPDATE user_encrypted_data SET created_at = ? WHERE id = ?")
    .bind(NaiveDateTime::parse_from_str("2026-01-02 00:00:00", "%Y-%m-%d %H:%M:%S").unwrap())
    .bind(second)
    .execute(pool)
    .await
    .unwrap();

  assert_eq!(
    state
      .database
      .get_encrypted_data_id_by_data_label(user_id, "first")
      .await
      .unwrap(),
    Some(first)
  );
  assert_eq!(
    state
      .database
      .get_encrypted_data_id_by_data_label(user_id, "absent")
      .await
      .unwrap(),
    None
  );

  let label = state
    .database
    .get_encrypted_data_by_id(first)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(label.data_label, "first");
  assert!(
    state
      .database
      .get_encrypted_data_by_id(999)
      .await
      .unwrap()
      .is_none()
  );

  let row = state
    .database
    .get_encrypted_data_row_by_id(first)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(row.user_id, user_id);
  assert_eq!(row.encrypted_data, "ciphertext");
  assert_eq!(row.encryption_nonce, "nonce");
  assert_eq!(row.encryption_salt, "salt");

  let rows = state
    .database
    .get_encrypted_data_for_user_id(user_id)
    .await
    .unwrap();
  assert_eq!(
    rows.iter().map(|row| row.id).collect::<Vec<_>>(),
    [second, first]
  );
  assert!(
    state
      .database
      .get_encrypted_data_for_user_id(other_user)
      .await
      .unwrap()
      .is_empty()
  );

  assert_eq!(
    state
      .database
      .update_encrypted_data(first, other_user, "wrong", "n", "s")
      .await
      .unwrap(),
    0
  );
  assert_eq!(
    state
      .database
      .update_encrypted_data(first, user_id, "updated", "new-nonce", "new-salt")
      .await
      .unwrap(),
    1
  );
  let updated = state
    .database
    .get_encrypted_data_row_by_id(first)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(updated.encrypted_data, "updated");
  assert_eq!(updated.encryption_nonce, "new-nonce");
  assert_eq!(updated.encryption_salt, "new-salt");

  assert_eq!(
    state
      .database
      .delete_encrypted_data(other_user, "first")
      .await
      .unwrap(),
    0
  );
  assert_eq!(
    state
      .database
      .delete_encrypted_data(user_id, "first")
      .await
      .unwrap(),
    1
  );
  assert!(
    state
      .database
      .get_encrypted_data_by_user_and_label(user_id, "first")
      .await
      .unwrap()
      .is_none()
  );
  state.database.close().await;
}

#[tokio::test]
async fn document_repository_lists_filters_and_upserts_documents() {
  let state = common::state().await;
  let old = state
    .database
    .upsert_historic_document(&HistoricDocumentInput {
      document_type: "thesis",
      academic_start: 2024,
      academic_end: 2025,
      semester: "sem1",
      exam_study_year: None,
      source_url: "https://example.invalid/old.pdf",
      filename: "old.pdf",
      etag: None,
      last_modified: None,
      payload_json: r#"{"events":[]}"#,
    })
    .await
    .unwrap();
  let new = state
    .database
    .upsert_historic_document(&HistoricDocumentInput {
      document_type: "thesis",
      academic_start: 2025,
      academic_end: 2026,
      semester: "sem2",
      exam_study_year: None,
      source_url: "https://example.invalid/new.pdf",
      filename: "new.pdf",
      etag: Some("etag"),
      last_modified: None,
      payload_json: r#"{"events":[1]}"#,
    })
    .await
    .unwrap();
  let exam = state
    .database
    .upsert_historic_document(&HistoricDocumentInput {
      document_type: "thesis",
      academic_start: 2025,
      academic_end: 2026,
      semester: "sem2",
      exam_study_year: Some(1),
      source_url: "https://example.invalid/exam.pdf",
      filename: "exam.pdf",
      etag: None,
      last_modified: Some("Wed, 21 Oct 2026 07:28:00 GMT"),
      payload_json: r#"{"events":[2]}"#,
    })
    .await
    .unwrap();
  state
    .database
    .upsert_historic_document(&HistoricDocumentInput {
      document_type: "exam",
      academic_start: 2025,
      academic_end: 2026,
      semester: "sem2",
      exam_study_year: Some(1),
      source_url: "https://example.invalid/type.pdf",
      filename: "type.pdf",
      etag: None,
      last_modified: None,
      payload_json: r#"{"events":[]}"#,
    })
    .await
    .unwrap();

  let without_exam_year = state
    .database
    .list_historic_documents("thesis", None, 10, false)
    .await
    .unwrap();
  assert_eq!(
    without_exam_year
      .iter()
      .map(|document| document.filename.as_str())
      .collect::<Vec<_>>(),
    ["exam.pdf", "new.pdf", "old.pdf"]
  );
  assert!(
    without_exam_year
      .iter()
      .all(|document| document.payload_json.is_none())
  );
  assert_eq!(without_exam_year[0].academic_start, 2025);
  assert_eq!(
    without_exam_year[0].source_url,
    "https://example.invalid/exam.pdf"
  );

  let with_exam_year = state
    .database
    .list_historic_documents("thesis", Some(1), 10, true)
    .await
    .unwrap();
  assert_eq!(with_exam_year.len(), 1);
  assert_eq!(with_exam_year[0].filename, "exam.pdf");
  assert_eq!(
    with_exam_year[0].payload_json.as_deref(),
    Some(r#"{"events":[2]}"#)
  );

  let limited = state
    .database
    .list_historic_documents("thesis", None, 1, false)
    .await
    .unwrap();
  assert_eq!(limited.len(), 1);
  assert_eq!(limited[0].filename, "exam.pdf");

  assert_eq!(
    state
      .database
      .find_historic_document("thesis", 2025, 2026, "sem2", None)
      .await
      .unwrap(),
    Some(new)
  );
  assert_eq!(
    state
      .database
      .find_historic_document("thesis", 2025, 2026, "sem2", Some(1))
      .await
      .unwrap(),
    Some(exam)
  );
  assert_eq!(
    state
      .database
      .find_historic_document("thesis", 2025, 2026, "sem2", Some(2))
      .await
      .unwrap(),
    None
  );
  let latest = state
    .database
    .find_latest_historic_document("thesis", 2025, 2026, "sem2", None)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(latest.id, new);
  assert_eq!(latest.filename, "new.pdf");

  assert_eq!(
    state
      .database
      .get_document_by_id(old)
      .await
      .unwrap()
      .unwrap()
      .filename,
    "old.pdf"
  );
  assert!(
    state
      .database
      .get_document_by_id(999)
      .await
      .unwrap()
      .is_none()
  );
  assert_eq!(state.database.delete_document_by_id(999).await.unwrap(), 0);
  assert_eq!(state.database.delete_document_by_id(old).await.unwrap(), 1);
  state.database.close().await;
}

#[tokio::test]
async fn schedule_repository_enforces_monotonic_sync_state() {
  let state = common::state().await;
  let published = Utc::now() - Duration::hours(2);
  let first_periods = [schedule_period(0, (8, 0), (9, 20))];

  assert!(state.database.get_sync_state().await.unwrap().is_none());
  assert!(
    state
      .database
      .get_default_schedule()
      .await
      .unwrap()
      .is_empty()
  );
  assert!(matches!(
    state
      .database
      .update_default_schedule(
        &ScheduleSyncStateRow {
          import_id: "empty".into(),
          published_at: published,
          last_checked_at: published,
        },
        &[],
      )
      .await,
    Err(DatabaseError::NoPeriods)
  ));

  state
    .database
    .update_default_schedule(
      &ScheduleSyncStateRow {
        import_id: "first".into(),
        published_at: published,
        last_checked_at: published,
      },
      &first_periods,
    )
    .await
    .unwrap();
  assert_eq!(
    state
      .database
      .get_sync_state()
      .await
      .unwrap()
      .unwrap()
      .import_id,
    "first"
  );
  assert_eq!(
    state
      .database
      .get_default_schedule()
      .await
      .unwrap()
      .iter()
      .map(|row| row.id.0)
      .collect::<Vec<_>>(),
    [0]
  );

  state
    .database
    .update_default_schedule(
      &ScheduleSyncStateRow {
        import_id: "older".into(),
        published_at: published - Duration::hours(1),
        last_checked_at: published,
      },
      &[schedule_period(0, (10, 0), (11, 20))],
    )
    .await
    .unwrap();
  assert_eq!(
    state.database.get_default_schedule().await.unwrap()[0].start_time,
    NaiveTime::from_hms_opt(8, 0, 0).unwrap()
  );

  state
    .database
    .update_default_schedule(
      &ScheduleSyncStateRow {
        import_id: "first".into(),
        published_at: published,
        last_checked_at: published,
      },
      &[schedule_period(0, (12, 0), (13, 20))],
    )
    .await
    .unwrap();
  assert_eq!(
    state.database.get_default_schedule().await.unwrap()[0].start_time,
    NaiveTime::from_hms_opt(8, 0, 0).unwrap()
  );

  state
    .database
    .update_default_schedule(
      &ScheduleSyncStateRow {
        import_id: "second".into(),
        published_at: published,
        last_checked_at: published,
      },
      &[schedule_period(0, (14, 0), (15, 20))],
    )
    .await
    .unwrap();
  let sync_state = state.database.get_sync_state().await.unwrap().unwrap();
  assert_eq!(sync_state.import_id, "second");
  assert_eq!(
    state.database.get_default_schedule().await.unwrap()[0].start_time,
    NaiveTime::from_hms_opt(14, 0, 0).unwrap()
  );

  let newer = Utc::now();
  state
    .database
    .update_default_schedule(
      &ScheduleSyncStateRow {
        import_id: "third".into(),
        published_at: newer,
        last_checked_at: newer,
      },
      &[
        schedule_period(0, (8, 0), (9, 20)),
        schedule_period(1, (9, 30), (10, 50)),
      ],
    )
    .await
    .unwrap();
  let sync_state = state.database.get_sync_state().await.unwrap().unwrap();
  assert_eq!(sync_state.import_id, "third");
  assert!(sync_state.published_at >= newer);
  assert_eq!(
    state.database.get_default_schedule().await.unwrap().len(),
    2
  );

  let touched = Utc::now() + Duration::seconds(1);
  state.database.touch_sync_state(touched).await.unwrap();
  let sync_state = state.database.get_sync_state().await.unwrap().unwrap();
  assert!(sync_state.last_checked_at >= touched);
  assert_eq!(
    state.database.get_default_schedule().await.unwrap().len(),
    2
  );
  state.database.close().await;
}
