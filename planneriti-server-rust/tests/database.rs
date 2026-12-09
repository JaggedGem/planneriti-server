mod common;

use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime, SubsecRound, Utc};
use pgtemp::PgTempDB;
use planneriti_server_rust::{
  config::{DatabaseConfig, PoolConfig, PostgresTls},
  db::{
    ConstraintKind, Database, DatabaseError,
    models::schedule::{ScheduleSyncStateRow, UpdateDateOverride, UpdateValue},
    repositories::{
      date_override::{ActiveUpdate, DateOverrideRepository},
      default_schedule::ScheduleRepository,
      document::{ExamThesisDocumentsRepository, HistoricDocumentInput},
      encrypted_data::EncryptedDataRepository,
      user::UserRepository,
    },
  },
  domain::schedule::{
    OverrideId, PeriodId,
    date_override::{
      DateOverrideFilters, DateOverrideSortField, DateOverrideSorting, Pagination, SortDirection,
      UpdateResult,
    },
    period::{OverrideMode, OverrideSource, SchedulePeriod},
  },
  services::schedule::DateOverrideService,
};
use pretty_assertions::assert_eq;
use sqlx::Executor;

#[tokio::test]
async fn postgres_migrations_create_all_application_tables() {
  let pg = PgTempDB::async_new().await;
  let config = common::postgres_config_from_pg(&pg, "planneriti_test");
  let database = common::connect_fresh(&pg, config).await;
  let pool = &database.0;

  let tables: Vec<String> = sqlx::query_scalar(
    "SELECT table_name FROM information_schema.tables
     WHERE table_schema = 'public'
       AND table_type = 'BASE TABLE'
       AND table_name != '_sqlx_migrations'
     ORDER BY table_name",
  )
  .fetch_all(pool)
  .await
  .unwrap();
  assert_eq!(
    tables,
    vec![
      "admin_sessions",
      "consensus_policies",
      "consensus_rounds",
      "contributors",
      "date_override_periods",
      "date_override_removed_periods",
      "date_overrides",
      "default_schedule",
      "exam_thesis_documents",
      "reputation_events",
      "schedule_candidates",
      "schedule_observations",
      "schedule_periods",
      "schedule_publications",
      "schedule_snapshots",
      "user_encrypted_data",
      "users",
    ]
  );

  let columns: Vec<String> = sqlx::query_scalar(
    "SELECT column_name FROM information_schema.columns
     WHERE table_schema = 'public' AND table_name = 'date_overrides'",
  )
  .fetch_all(pool)
  .await
  .unwrap();
  assert!(columns.iter().any(|column| column == "recover_from_date"));

  let override_schema: (bool, bool, bool) = sqlx::query_as(
    r#"
    SELECT
      (SELECT COUNT(*) = 4
       FROM information_schema.columns
       WHERE table_schema = 'public'
         AND table_name IN (
           'date_overrides',
           'date_override_periods',
           'date_override_removed_periods'
         )
         AND column_name IN ('created_at', 'updated_at')
         AND is_nullable = 'NO'
         AND data_type = 'timestamp with time zone'
         AND column_default IS NOT NULL),
      (SELECT COUNT(*) = 4
       FROM information_schema.columns
       WHERE table_schema = 'public'
         AND table_name IN ('date_override_periods', 'date_override_removed_periods')
         AND column_name IN ('override_id', 'period_index')
         AND is_nullable = 'NO'),
      (SELECT COUNT(*) = 2
       FROM pg_constraint
       WHERE conrelid IN (
         'date_override_periods'::regclass,
         'date_override_removed_periods'::regclass
       )
         AND contype = 'u'
         AND pg_get_constraintdef(oid) = 'UNIQUE (override_id, period_index)')
    "#,
  )
  .fetch_one(pool)
  .await
  .unwrap();
  assert_eq!(override_schema, (true, true, true));

  // Migrations must be idempotent.
  database.migrate().await.unwrap();
  database.close().await;
}

#[tokio::test]
async fn connecting_does_not_run_migrations() {
  let pg = PgTempDB::async_new().await;
  let mut config = common::postgres_config_from_pg(&pg, "planneriti_test");
  config.name = format!("planneriti_test_connect_{}", std::process::id());
  common::create_database(&pg, &config).await;

  let database = Database::connect(&config).await.unwrap();
  let tables: i64 = sqlx::query_scalar(
    "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'public'",
  )
  .fetch_one(&database.0)
  .await
  .unwrap();
  assert_eq!(tables, 0, "Connecting must not perform schema migrations");
  database.close().await;

  // Re-connecting must not create or migrate either.
  let database = Database::connect(&config).await.unwrap();
  let tables: i64 = sqlx::query_scalar(
    "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'public'",
  )
  .fetch_one(&database.0)
  .await
  .unwrap();
  assert_eq!(tables, 0);
  database.close().await;

  common::drop_database(&pg, &config).await;
}

#[tokio::test]
async fn schedule_refresh_updates_last_checked_without_rewriting_periods() {
  let (state, _pg) = common::state().await;
  let pool = &state.database.0;
  let initial = Utc::now() - Duration::minutes(5);
  sqlx::query(
    "INSERT INTO default_schedule (id, import_id, published_at, last_checked_at)
     VALUES (1, 'same-import', $1, $2)",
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

  let refreshed = Utc::now().trunc_subsecs(6);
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

async fn insert(
  transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
  value: &str,
) -> Result<(), sqlx::Error> {
  sqlx::query("INSERT INTO test_values (value) VALUES ($1)")
    .bind(value)
    .execute(&mut **transaction)
    .await?;
  Ok(())
}

async fn transaction_contract(database: &Database) {
  database
    .0
    .execute("CREATE TEMP TABLE test_values (value TEXT UNIQUE NOT NULL CHECK(length(value)>0))")
    .await
    .unwrap();
  let mut committed = database.0.begin().await.unwrap();
  insert(&mut committed, "committed").await.unwrap();
  committed.commit().await.unwrap();
  let mut rolled_back = database.0.begin().await.unwrap();
  insert(&mut rolled_back, "rolled_back").await.unwrap();
  rolled_back.rollback().await.unwrap();
  let mut dropped = database.0.begin().await.unwrap();
  insert(&mut dropped, "dropped").await.unwrap();
  drop(dropped);
  // Failure after a successful write must roll back the entire unit of work.
  let mut failed = database.0.begin().await.unwrap();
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
  let values: Vec<String> = sqlx::query_scalar("SELECT value FROM test_values")
    .fetch_all(&database.0)
    .await
    .unwrap();
  assert_eq!(values, ["committed"]);
  let mut check = database.0.begin().await.unwrap();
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
async fn transactions_commit_rollback_and_classify_constraints() {
  let (state, _pg) = common::state().await;
  transaction_contract(&state.database).await;
  let pool = &state.database.0;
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
  state.database.close().await;
}

#[tokio::test]
async fn exhausted_and_closed_pools_fail_with_typed_errors() {
  let (state, _pg) = common::state().await;
  let pool = &state.database.0;
  let held = pool.acquire().await.unwrap();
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
    state.database.0.begin().await.map_err(DatabaseError::from),
    Err(DatabaseError::Unavailable { .. })
  ));
}

#[tokio::test]
async fn invalid_pool_options_return_an_error_instead_of_panicking() {
  let config = DatabaseConfig {
    pool: PoolConfig {
      max_connections: 0,
      ..Default::default()
    },
    ..common::postgres_config()
  };
  assert!(matches!(
    Database::connect(&config).await,
    Err(DatabaseError::InvalidConfiguration)
  ));
}

#[tokio::test]
async fn postgres_statement_timeout_cancels_queries_without_poisoning_the_pool() {
  let (state, _pg) = common::state().await;
  let database = state.database;
  let error = sqlx::query("SELECT pg_sleep(10)")
    .execute(&database.0)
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
async fn postgres_verified_tls_never_falls_back_to_plaintext() {
  let pg = PgTempDB::async_new().await;
  let mut config = common::postgres_config_from_pg(&pg, "postgres");
  let plaintext = Database::connect(&config).await.unwrap();
  let ssl: String = sqlx::query_scalar("SHOW ssl")
    .fetch_one(&plaintext.0)
    .await
    .unwrap();
  assert_eq!(ssl, "off");
  plaintext.close().await;

  config.tls = PostgresTls::VerifyFull;
  assert!(matches!(
    Database::connect(&config).await,
    Err(DatabaseError::Connection { .. })
  ));
}

async fn insert_override(
  pool: &sqlx::PgPool,
  date: &str,
  mode: &str,
  reason: &str,
  source: &str,
  is_active: bool,
) -> i64 {
  sqlx::query_scalar(
    "INSERT INTO date_overrides (date, mode, reason, source, is_active)
     VALUES ($1, $2, $3, $4, $5) RETURNING id",
  )
  .bind(date.parse::<NaiveDate>().unwrap())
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
  let (state, _pg) = common::state().await;
  let pool = &state.database.0;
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

  let expires = (Utc::now() + Duration::hours(1))
    .trunc_subsecs(6)
    .naive_utc();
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
  state
    .database
    .set_reset_token(id, Some("reset-token"), Some(expires - Duration::hours(2)))
    .await
    .unwrap();
  assert!(
    state
      .database
      .get_user_by_reset_token("reset-token")
      .await
      .unwrap()
      .is_none()
  );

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
  let (state, _pg) = common::state().await;
  let pool = &state.database.0;
  let first = insert_override(pool, "2026-01-01", "empty", "New year", "import", true).await;
  let second = insert_override(pool, "2026-01-02", "modify", "Exam", "manual", true).await;
  let third = insert_override(pool, "2026-01-03", "replace", "Inactive", "ocr", false).await;
  sqlx::query(
    "INSERT INTO date_override_periods (override_id, period_index, start_time, end_time)
     VALUES ($1, 2, '10:00', '11:20'), ($1, 0, '08:15', '09:35')",
  )
  .bind(second)
  .execute(pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO date_override_removed_periods (override_id, period_index) VALUES ($1, 1)",
  )
  .bind(second)
  .execute(pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO date_override_periods (override_id, period_index, start_time, end_time)
     VALUES ($1, 1, '09:00', '10:00')",
  )
  .bind(third)
  .execute(pool)
  .await
  .unwrap();

  let overrides = state
    .database
    .list(
      &DateOverrideFilters::default(),
      &Pagination::new(None, None),
      &DateOverrideSorting {
        field: DateOverrideSortField::Date,
        direction: SortDirection::Asc,
      },
    )
    .await
    .unwrap();
  assert_eq!(
    overrides
      .items
      .iter()
      .map(|row| row.id.0)
      .collect::<Vec<_>>(),
    [first, second, third]
  );
  assert!(matches!(
    overrides.items[0].mode,
    planneriti_server_rust::domain::schedule::period::OverrideMode::Empty
  ));
  assert!(matches!(
    overrides.items[0].source,
    planneriti_server_rust::domain::schedule::period::OverrideSource::Import
  ));
  assert!(matches!(
    overrides.items[1].mode,
    planneriti_server_rust::domain::schedule::period::OverrideMode::Modify
  ));
  assert!(matches!(
    overrides.items[2].source,
    planneriti_server_rust::domain::schedule::period::OverrideSource::Ocr
  ));
  assert!(!overrides.items[2].is_active);

  sqlx::query(
    "UPDATE date_overrides
     SET created_at = DATE '2026-01-01' + CASE id WHEN $1 THEN 2 WHEN $2 THEN 0 ELSE 1 END,
         updated_at = DATE '2026-01-04' + CASE id WHEN $1 THEN 0 WHEN $2 THEN 2 ELSE 1 END",
  )
  .bind(first)
  .bind(second)
  .execute(pool)
  .await
  .unwrap();
  for (field, expected) in [
    (DateOverrideSortField::CreatedAt, [second, third, first]),
    (DateOverrideSortField::UpdatedAt, [first, third, second]),
    (DateOverrideSortField::IsActive, [third, first, second]),
  ] {
    let result = state
      .database
      .list(
        &DateOverrideFilters::default(),
        &Pagination::default(),
        &DateOverrideSorting {
          field,
          direction: SortDirection::Asc,
        },
      )
      .await
      .unwrap();
    assert_eq!(
      result.items.iter().map(|row| row.id.0).collect::<Vec<_>>(),
      expected,
      "{field:?}"
    );
  }

  let periods = &overrides.items[1].periods;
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
    overrides.items[1]
      .removals
      .iter()
      .map(|period| period.0)
      .collect::<Vec<_>>(),
    [1]
  );
  assert_eq!(
    overrides.items[2]
      .periods
      .iter()
      .map(|period| period.id.0)
      .collect::<Vec<_>>(),
    [1]
  );

  let january_first = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
  let january_second = NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
  let january_third = NaiveDate::from_ymd_opt(2026, 1, 3).unwrap();
  let sorting = &DateOverrideSorting {
    field: DateOverrideSortField::Date,
    direction: SortDirection::Asc,
  };
  let pagination = &Pagination::new(None, None);
  let all_paged = state
    .database
    .list(
      &DateOverrideFilters {
        start_date: None,
        end_date: None,
        is_active: None,
        search: None,
      },
      pagination,
      sorting,
    )
    .await
    .unwrap();
  assert_eq!(all_paged.items.len(), 3);
  assert_eq!(all_paged.items[1].periods.len(), 2);
  assert_eq!(
    all_paged.items[1]
      .removals
      .iter()
      .map(|period| period.0)
      .collect::<Vec<_>>(),
    [1]
  );
  assert_eq!(
    all_paged.items[2]
      .periods
      .iter()
      .map(|period| period.id.0)
      .collect::<Vec<_>>(),
    [1]
  );
  assert_eq!(
    state
      .database
      .list(
        &DateOverrideFilters {
          start_date: Some(january_second),
          end_date: None,
          is_active: None,
          search: None,
        },
        pagination,
        sorting,
      )
      .await
      .unwrap()
      .items
      .len(),
    2
  );
  assert_eq!(
    state
      .database
      .list(
        &DateOverrideFilters {
          start_date: None,
          end_date: Some(january_first),
          is_active: None,
          search: None,
        },
        pagination,
        sorting,
      )
      .await
      .unwrap()
      .items
      .len(),
    1
  );
  assert_eq!(
    state
      .database
      .list(
        &DateOverrideFilters {
          start_date: Some(january_third),
          end_date: Some(january_third),
          is_active: None,
          search: None,
        },
        pagination,
        sorting,
      )
      .await
      .unwrap()
      .items
      .len(),
    1
  );
  assert!(
    state
      .database
      .list(
        &DateOverrideFilters {
          start_date: Some(january_third),
          end_date: Some(january_first),
          is_active: None,
          search: None,
        },
        pagination,
        sorting,
      )
      .await
      .unwrap()
      .items
      .is_empty()
  );

  assert!(
    state
      .database
      .find_by_date(january_third)
      .await
      .unwrap()
      .is_none()
  );
  let found = state
    .database
    .find_by_date(january_second)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(found.id.0, second);
  assert_eq!(found.reason, "Exam");
  assert_eq!(found.periods.len(), 2);
  assert_eq!(
    found
      .removals
      .iter()
      .map(|period| period.0)
      .collect::<Vec<_>>(),
    [1]
  );

  state.database.close().await;
}

#[tokio::test]
async fn date_override_repository_updates_periods_and_removals() {
  let (state, _pg) = common::state().await;
  let pool = &state.database.0;
  let override_id =
    insert_override(pool, "2026-02-10", "modify", "Old reason", "manual", true).await;

  sqlx::query(
    "INSERT INTO date_override_periods (override_id, period_index, start_time, end_time)
     VALUES ($1, 1, '09:00', '10:00')",
  )
  .bind(override_id)
  .execute(pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO date_override_removed_periods (override_id, period_index)
     VALUES ($1, 2)",
  )
  .bind(override_id)
  .execute(pool)
  .await
  .unwrap();

  let recovery_date = NaiveDate::from_ymd_opt(2026, 2, 3).unwrap();
  let updated = state
    .database
    .update(
      OverrideId::new(override_id),
      "first-editor".to_owned(),
      UpdateDateOverride {
        mode: UpdateValue::Update(OverrideMode::Replace),
        reason: UpdateValue::Update("New reason".to_string()),
        replace_weekday: UpdateValue::Update(Some("monday".into())),
        recover_from_date: UpdateValue::Update(Some(recovery_date)),
        is_active: UpdateValue::Update(false),
        source: UpdateValue::Update(OverrideSource::Ocr),
        periods: UpdateValue::Update(vec![
          schedule_period(3, (11, 0), (12, 20)),
          schedule_period(6, (13, 0), (14, 0)),
        ]),
        removals: UpdateValue::Update(vec![PeriodId::new(4), PeriodId::new(5)]),
      },
    )
    .await
    .unwrap();
  let updated = match updated {
    UpdateResult::Updated(updated) => updated,
    _ => panic!("expected updated date override"),
  };

  assert_eq!(updated.reason, "New reason");
  assert!(matches!(updated.mode, OverrideMode::Replace));
  assert!(matches!(updated.source, OverrideSource::Ocr));
  assert!(!updated.is_active);
  let (weekday, recovered_from): (String, NaiveDate) =
    sqlx::query_as("SELECT replace_weekday, recover_from_date FROM date_overrides WHERE id = $1")
      .bind(override_id)
      .fetch_one(pool)
      .await
      .unwrap();
  assert_eq!(weekday, "monday");
  assert_eq!(recovered_from, recovery_date);
  assert_eq!(
    updated
      .periods
      .iter()
      .map(|period| period.id.0)
      .collect::<Vec<_>>(),
    [3, 6]
  );
  assert_eq!(
    updated.periods[0].start_time,
    NaiveTime::from_hms_opt(11, 0, 0).unwrap()
  );
  assert_eq!(
    updated
      .removals
      .iter()
      .map(|period| period.0)
      .collect::<Vec<_>>(),
    [4, 5]
  );

  let unchanged = state
    .database
    .update(
      OverrideId::new(override_id),
      "another-editor".to_owned(),
      UpdateDateOverride {
        mode: UpdateValue::Update(OverrideMode::Replace),
        reason: UpdateValue::Update("New reason".to_string()),
        replace_weekday: UpdateValue::Update(Some("monday".into())),
        recover_from_date: UpdateValue::Update(Some(recovery_date)),
        is_active: UpdateValue::Update(false),
        source: UpdateValue::Update(OverrideSource::Ocr),
        periods: UpdateValue::Update(vec![
          schedule_period(6, (13, 0), (14, 0)),
          schedule_period(3, (11, 0), (12, 20)),
        ]),
        removals: UpdateValue::Update(vec![PeriodId::new(5), PeriodId::new(4)]),
      },
    )
    .await
    .unwrap();
  assert!(matches!(unchanged, UpdateResult::Unchanged(_)));

  let missing = state
    .database
    .update(
      OverrideId::new(i64::MAX),
      "another-editor".to_owned(),
      UpdateDateOverride {
        mode: UpdateValue::Unchanged,
        reason: UpdateValue::Unchanged,
        replace_weekday: UpdateValue::Unchanged,
        recover_from_date: UpdateValue::Unchanged,
        is_active: UpdateValue::Unchanged,
        source: UpdateValue::Unchanged,
        periods: UpdateValue::Update(Vec::new()),
        removals: UpdateValue::Update(Vec::new()),
      },
    )
    .await
    .unwrap();
  assert!(matches!(missing, UpdateResult::NotFound));

  state.database.close().await;
}

#[tokio::test]
async fn date_override_mutations_return_affected_dates() {
  let (state, _pg) = common::state().await;
  let pool = &state.database.0;
  let first = insert_override(pool, "2026-03-01", "modify", "", "manual", true).await;
  let second = insert_override(pool, "2026-03-02", "modify", "", "manual", true).await;
  let third = insert_override(pool, "2026-03-03", "modify", "", "manual", true).await;

  assert_eq!(
    state
      .database
      .delete(OverrideId::new(i64::MAX))
      .await
      .unwrap(),
    None
  );
  assert_eq!(
    state.database.delete(OverrideId::new(first)).await.unwrap(),
    Some(NaiveDate::from_ymd_opt(2026, 3, 1).unwrap())
  );

  let deleted = state
    .database
    .bulk_delete(&[OverrideId::new(second), OverrideId::new(i64::MAX)])
    .await
    .unwrap();
  assert_eq!(
    deleted,
    [(
      OverrideId::new(second),
      NaiveDate::from_ymd_opt(2026, 3, 2).unwrap()
    )]
  );
  assert!(state.database.bulk_delete(&[]).await.unwrap().is_empty());

  let updated = state
    .database
    .bulk_update_active(
      &[
        ActiveUpdate {
          id: OverrideId::new(third),
          is_active: true,
        },
        ActiveUpdate {
          id: OverrideId::new(third),
          is_active: false,
        },
        ActiveUpdate {
          id: OverrideId::new(i64::MAX),
          is_active: false,
        },
      ],
      None,
    )
    .await
    .unwrap();
  assert_eq!(updated.len(), 1);
  assert_eq!(updated[0].id, OverrideId::new(third));
  assert_eq!(
    updated[0].changed_date,
    Some(NaiveDate::from_ymd_opt(2026, 3, 3).unwrap())
  );

  let active: bool = sqlx::query_scalar("SELECT is_active FROM date_overrides WHERE id = $1")
    .bind(third)
    .fetch_one(pool)
    .await
    .unwrap();
  assert!(!active);
  assert!(
    state
      .database
      .bulk_update_active(&[], None)
      .await
      .unwrap()
      .is_empty()
  );

  state.database.close().await;
}

#[tokio::test]
async fn date_override_service_reads_active_ranges_and_updates_overrides() {
  let (state, _pg) = common::state().await;
  let pool = &state.database.0;
  sqlx::query(
    r#"
    INSERT INTO date_overrides (date, mode, reason, source, is_active)
    SELECT DATE '2026-01-01' + day_offset, 'modify', '', 'manual', TRUE
    FROM generate_series(0, 100) AS dates(day_offset)
    "#,
  )
  .execute(pool)
  .await
  .unwrap();
  insert_override(pool, "2026-04-12", "modify", "", "manual", false).await;

  let deleted_date = NaiveDate::from_ymd_opt(2026, 4, 12).unwrap();
  let service = DateOverrideService::new(state.database.clone());
  let overrides = service
    .get_for_date_range(
      NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
      NaiveDate::from_ymd_opt(2026, 4, 11).unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(overrides.len(), 101);
  assert!(overrides.windows(2).all(|pair| pair[0].date < pair[1].date));

  assert!(service.get_for_date(deleted_date).await.unwrap().is_none());
  assert!(
    service
      .get_for_date_range(deleted_date, overrides[0].date)
      .await
      .unwrap()
      .is_empty()
  );
  let first_date = overrides[0].date;
  let first = service.get_for_date(first_date).await.unwrap().unwrap();
  assert_eq!(first.date, first_date);

  let deleted_id: i64 = sqlx::query_scalar("SELECT id FROM date_overrides WHERE date = $1")
    .bind(deleted_date)
    .fetch_one(pool)
    .await
    .unwrap();
  assert!(service.delete(OverrideId::new(deleted_id)).await.unwrap());

  assert!(!service.delete(OverrideId::new(i64::MAX)).await.unwrap());

  let bulk_dates = [
    NaiveDate::from_ymd_opt(2026, 4, 13).unwrap(),
    NaiveDate::from_ymd_opt(2026, 4, 14).unwrap(),
  ];
  let first = insert_override(pool, "2026-04-13", "modify", "", "manual", true).await;
  let second = insert_override(pool, "2026-04-14", "modify", "", "manual", true).await;
  let ids = [first, i64::MAX, second, first, i64::MAX - 1, i64::MAX].map(OverrideId::new);
  let result = service.bulk_delete(&ids).await.unwrap();
  assert_eq!(result.requested, 4);
  assert_eq!(result.affected, 2);
  assert_eq!(
    result.not_found_ids,
    [OverrideId::new(i64::MAX), OverrideId::new(i64::MAX - 1)]
  );
  for date in bulk_dates {
    assert!(service.get_for_date(date).await.unwrap().is_none());
  }

  let active_date = NaiveDate::from_ymd_opt(2026, 4, 15).unwrap();
  let active_id = insert_override(pool, "2026-04-15", "modify", "", "manual", true).await;
  let unchanged = service
    .bulk_update_active(
      &[ActiveUpdate {
        id: OverrideId::new(active_id),
        is_active: true,
      }],
      None,
    )
    .await
    .unwrap();
  assert_eq!(unchanged.affected, 0);
  assert_eq!(unchanged.unchanged, 1);
  assert!(service.get_for_date(active_date).await.unwrap().is_some());

  let updated = service
    .bulk_update_active(
      &[ActiveUpdate {
        id: OverrideId::new(active_id),
        is_active: false,
      }],
      None,
    )
    .await
    .unwrap();
  assert_eq!(updated.affected, 1);
  assert_eq!(updated.unchanged, 0);
  assert!(service.get_for_date(active_date).await.unwrap().is_none());

  state.database.close().await;
}

#[tokio::test]
async fn date_override_repository_rejects_invalid_database_values() {
  let (state, _pg) = common::state().await;
  let pool = &state.database.0;
  insert_override(pool, "2026-02-01", "unknown", "", "manual", true).await;
  assert!(matches!(
    state
      .database
      .list(
        &DateOverrideFilters::default(),
        &Pagination::new(None, None),
        &DateOverrideSorting::default()
      )
      .await,
    Err(DatabaseError::Domain(_))
  ));
  assert!(matches!(
    state
      .database
      .find_by_date(NaiveDate::from_ymd_opt(2026, 2, 1).unwrap())
      .await,
    Err(DatabaseError::Domain(_))
  ));
  sqlx::query("DELETE FROM date_overrides WHERE date = '2026-02-01'")
    .execute(pool)
    .await
    .unwrap();

  let valid = insert_override(pool, "2026-02-02", "modify", "", "manual", true).await;
  sqlx::query(
    "INSERT INTO date_override_periods (override_id, period_index, start_time, end_time)
     VALUES ($1, -1, '08:00', '09:20')",
  )
  .bind(valid)
  .execute(pool)
  .await
  .unwrap();
  assert!(matches!(
    state
      .database
      .list(
        &DateOverrideFilters::default(),
        &Pagination::new(None, None),
        &DateOverrideSorting::default()
      )
      .await,
    Err(DatabaseError::Domain(_))
  ));
  assert!(matches!(
    state
      .database
      .find_by_date(NaiveDate::from_ymd_opt(2026, 2, 2).unwrap())
      .await,
    Err(DatabaseError::Domain(_))
  ));
  sqlx::query("DELETE FROM date_override_periods WHERE override_id = $1")
    .bind(valid)
    .execute(pool)
    .await
    .unwrap();
  sqlx::query(
    "INSERT INTO date_override_removed_periods (override_id, period_index) VALUES ($1, -1)",
  )
  .bind(valid)
  .execute(pool)
  .await
  .unwrap();
  assert!(matches!(
    state
      .database
      .list(
        &DateOverrideFilters::default(),
        &Pagination::new(None, None),
        &DateOverrideSorting::default()
      )
      .await,
    Err(DatabaseError::Domain(_))
  ));
  assert!(matches!(
    state
      .database
      .find_by_date(NaiveDate::from_ymd_opt(2026, 2, 2).unwrap())
      .await,
    Err(DatabaseError::Domain(_))
  ));
  state.database.close().await;
}

#[tokio::test]
async fn encrypted_data_repository_supports_all_lookup_and_update_paths() {
  let (state, _pg) = common::state().await;
  let pool = &state.database.0;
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
  sqlx::query("UPDATE user_encrypted_data SET created_at = $1 WHERE id = $2")
    .bind(NaiveDateTime::parse_from_str("2026-01-01 00:00:00", "%Y-%m-%d %H:%M:%S").unwrap())
    .bind(first)
    .execute(pool)
    .await
    .unwrap();
  sqlx::query("UPDATE user_encrypted_data SET created_at = $1 WHERE id = $2")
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
    .get_encrypted_data_metadata(user_id, first)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(label.data_label, "first");
  assert!(
    state
      .database
      .get_encrypted_data_metadata(user_id, 999)
      .await
      .unwrap()
      .is_none()
  );

  let row = state
    .database
    .get_encrypted_data_by_id(user_id, first)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(row.user_id, user_id);
  assert_eq!(row.encrypted_data, "ciphertext");
  assert!(
    state
      .database
      .get_encrypted_data_by_id(user_id + 1, first)
      .await
      .unwrap()
      .is_none()
  );
  assert!(
    state
      .database
      .get_encrypted_data_metadata(user_id + 1, first)
      .await
      .unwrap()
      .is_none()
  );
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
    .get_encrypted_data_by_id(user_id, first)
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
  let (state, _pg) = common::state().await;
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
  let updated_id = state
    .database
    .upsert_historic_document(&HistoricDocumentInput {
      document_type: "thesis",
      academic_start: 2025,
      academic_end: 2026,
      semester: "sem2",
      exam_study_year: None,
      source_url: "https://example.invalid/revised.pdf",
      filename: "revised.pdf",
      etag: None,
      last_modified: Some("Mon, 09 Mar 2026 10:00:00 GMT"),
      payload_json: r#"{"events":[3]}"#,
    })
    .await
    .unwrap();
  assert_eq!(updated_id, new);
  let revised = state
    .database
    .get_document_by_id(new)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(revised.filename, "revised.pdf");
  assert_eq!(revised.source_url, "https://example.invalid/revised.pdf");
  assert_eq!(revised.etag, None);
  assert!(revised.last_modified.is_some());
  assert_eq!(revised.payload_json, r#"{"events":[3]}"#);
  assert_eq!(revised.created_at, latest.created_at);

  assert_eq!(state.database.delete_document_by_id(999).await.unwrap(), 0);
  assert_eq!(state.database.delete_document_by_id(old).await.unwrap(), 1);
  state.database.close().await;
}

#[tokio::test]
async fn schedule_repository_enforces_monotonic_sync_state() {
  let (state, _pg) = common::state().await;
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
  let applied = state
    .database
    .update_default_schedule(
      &ScheduleSyncStateRow {
        import_id: "late-result".into(),
        published_at: published,
        last_checked_at: published - Duration::seconds(1),
      },
      &[schedule_period(0, (16, 0), (17, 20))],
    )
    .await
    .unwrap();
  assert!(!applied);
  let sync_state = state.database.get_sync_state().await.unwrap().unwrap();
  assert_eq!(sync_state.import_id, "second");
  assert_eq!(
    state.database.get_default_schedule().await.unwrap()[0].start_time,
    NaiveTime::from_hms_opt(14, 0, 0).unwrap()
  );

  let newer = Utc::now().trunc_subsecs(6);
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

  let touched = (Utc::now() + Duration::seconds(1)).trunc_subsecs(6);
  state.database.touch_sync_state(touched).await.unwrap();
  let sync_state = state.database.get_sync_state().await.unwrap().unwrap();
  assert!(sync_state.last_checked_at >= touched);
  assert_eq!(
    state.database.get_default_schedule().await.unwrap().len(),
    2
  );
  state.database.close().await;
}

#[tokio::test]
async fn concurrent_document_upsert_reuses_the_inserted_id_and_updates_metadata() {
  let pg = PgTempDB::async_new().await;
  let mut config = common::postgres_config_from_pg(&pg, "planneriti_test");
  config.pool.max_connections = 3;
  config.pool.acquire_timeout_secs = 5;
  config.pool.statement_timeout_secs = 10;
  let database = common::connect_fresh(&pg, config).await;

  let mut concurrent_insert = database.0.begin().await.unwrap();
  let existing_id: i64 = sqlx::query_scalar(
    "INSERT INTO exam_thesis_documents
     (document_type, academic_start, academic_end, semester, source_url, filename, payload_json)
     VALUES ('thesis', 2025, 2026, 'sem1', 'https://example.invalid/old.pdf', 'old.pdf', '{}')
     RETURNING id",
  )
  .fetch_one(&mut *concurrent_insert)
  .await
  .unwrap();

  let writer = database.clone();
  let upsert = tokio::spawn(async move {
    writer
      .upsert_historic_document(&HistoricDocumentInput {
        document_type: "thesis",
        academic_start: 2025,
        academic_end: 2026,
        semester: "sem1",
        exam_study_year: None,
        source_url: "https://example.invalid/new.pdf",
        filename: "new.pdf",
        etag: Some("new-etag"),
        last_modified: Some("Mon, 09 Mar 2026 10:00:00 GMT"),
        payload_json: r#"{"events":[1]}"#,
      })
      .await
  });

  // Wait until the upsert reaches INSERT while the conflicting row is still uncommitted.
  use tokio::time::{Duration as StdDuration, sleep, timeout};
  timeout(StdDuration::from_secs(5), async {
    loop {
      let blocked: bool = sqlx::query_scalar(
        "SELECT EXISTS (
           SELECT 1 FROM pg_stat_activity
           WHERE datname = current_database()
             AND wait_event_type = 'Lock'
             AND query LIKE '%INSERT INTO exam_thesis_documents%'
         )",
      )
      .fetch_one(&database.0)
      .await
      .unwrap();
      if blocked {
        break;
      }
      sleep(StdDuration::from_millis(10)).await;
    }
  })
  .await
  .expect("the upsert should wait for the conflicting insert");
  concurrent_insert.commit().await.unwrap();

  assert_eq!(upsert.await.unwrap().unwrap(), existing_id);
  let documents = database
    .list_historic_documents("thesis", None, 10, true)
    .await
    .unwrap();
  assert_eq!(documents.len(), 1);
  let document = database
    .get_document_by_id(existing_id)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(document.filename, "new.pdf");
  assert_eq!(document.source_url, "https://example.invalid/new.pdf");
  assert_eq!(document.etag.as_deref(), Some("new-etag"));
  assert_eq!(
    document.last_modified.as_deref(),
    Some("Mon, 09 Mar 2026 10:00:00 GMT")
  );
  assert_eq!(document.payload_json, r#"{"events":[1]}"#);
}

#[tokio::test]
async fn creating_an_override_is_atomic_and_rejects_an_existing_date() {
  use planneriti_server_rust::domain::schedule::date_override::NewDateOverride;

  let (state, _pg) = common::state().await;
  let date = NaiveDate::from_ymd_opt(2026, 3, 18).unwrap();
  let new_override = |removals| NewDateOverride {
    date,
    mode: OverrideMode::Modify,
    reason: "School event".into(),
    replace_weekday: None,
    recover_from_date: None,
    is_active: true,
    source: OverrideSource::Manual,
    updated_by: Some("admin".into()),
    periods: vec![schedule_period(0, (8, 0), (9, 20))],
    removals,
  };

  let removed_period = PeriodId::new(1);
  assert!(matches!(
    state
      .database
      .create(new_override(vec![removed_period, removed_period]))
      .await,
    Err(DatabaseError::Constraint {
      kind: ConstraintKind::Unique,
      ..
    })
  ));
  assert!(state.database.find_by_date(date).await.unwrap().is_none());

  let created = state
    .database
    .create(new_override(vec![removed_period]))
    .await
    .unwrap();
  assert!(matches!(
    state.database.create(new_override(vec![])).await,
    Err(DatabaseError::DateOverrideAlreadyExists)
  ));
  let stored = state
    .database
    .find_by_id(created.id)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(stored.periods.len(), 1);
  assert_eq!(stored.periods[0].id.0, 0);
  assert!(matches!(stored.removals.as_slice(), [PeriodId(1)]));
}

#[tokio::test]
async fn readiness_has_a_shorter_deadline_than_pool_acquisition() {
  use tokio::time::{self, Duration as StdDuration, Instant};

  let pg = PgTempDB::async_new().await;
  let mut config = common::postgres_config_from_pg(&pg, "postgres");
  config.pool.acquire_timeout_secs = 30;
  let database = Database::connect(&config).await.unwrap();
  let connection = database.0.acquire().await.unwrap();

  time::pause();
  let start = Instant::now();
  assert!(matches!(
    database.health_check().await,
    Err(DatabaseError::Timeout {
      source: sqlx::Error::PoolTimedOut
    })
  ));
  let elapsed = start.elapsed();
  let expected = StdDuration::from_secs(2)..=StdDuration::from_millis(2010);
  assert!(
    expected.contains(&elapsed),
    "readiness returned after {elapsed:?}"
  );

  time::resume();
  drop(connection);
  assert!(database.health_check().await.is_ok());
}
