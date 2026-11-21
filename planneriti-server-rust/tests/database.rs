mod common;

use chrono::{Duration, NaiveDate, Utc};
use planneriti_server_rust::{
  config::{DatabaseConfig, PoolConfig, PostgresTls},
  db::{
    ConstraintKind, Database, DatabaseError, DatabaseTransaction,
    repositories::{
      document::{ExamThesisDocumentsRepository, HistoricDocumentInput},
      encrypted_data::EncryptedDataRepository,
      schedule::DateOverrideRepository,
      schedule_repository::ScheduleRepository,
      user::UserRepository,
    },
  },
};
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

  let override_row = database
    .find_date_override(NaiveDate::from_ymd_opt(2025, 12, 17).unwrap(), None)
    .await
    .unwrap()
    .unwrap();
  let removed = database
    .list_period_removals_by_date_override_id(override_row.id)
    .await
    .unwrap();
  assert_eq!(
    removed
      .iter()
      .map(|row| row.period_index)
      .collect::<Vec<_>>(),
    [4]
  );

  sqlx::query(
    "INSERT INTO date_overrides (date, mode, reason, group_id, is_active)
     VALUES ('2025-12-18', 'replace', 'group override', 'P-2422', TRUE)",
  )
  .execute(pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO date_overrides (date, mode, reason, group_id, is_active)
     VALUES ('2025-12-18', 'replace', 'active global override', '', TRUE)",
  )
  .execute(pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO date_overrides (date, mode, reason, group_id, is_active)
     VALUES ('2025-12-18', 'replace', 'inactive group override', 'P-2423', FALSE)",
  )
  .execute(pool)
  .await
  .unwrap();
  let exact = database
    .find_date_override(
      NaiveDate::from_ymd_opt(2025, 12, 18).unwrap(),
      Some("P-2423"),
    )
    .await
    .unwrap()
    .unwrap();
  assert_eq!(exact.reason, "active global override");
  assert_eq!(exact.is_active, Some(true));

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
