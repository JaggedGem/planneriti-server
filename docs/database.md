# PlannerITI database reference

The application supports SQLite for development and PostgreSQL in deployment.
Set `DB_ENGINE=sqlite` and `SQLITE_PATH` for local work. Do not point rewrite
tests at production.

## Tables

### `users`

`id` is the primary key; `email` is `NOT NULL UNIQUE`. Columns are `email`,
`password_hash`, `encryption_salt`, `encryption_nonce`, `is_active`,
`is_verified`, `verification_token`, `reset_token`, `reset_token_expires`,
`created_at`, and `last_login`. There are no explicit secondary indexes; the
unique email constraint is indexed by both engines.

### `user_encrypted_data`

`id` is the primary key. `user_id` is a required foreign key to `users(id)`
with `ON DELETE CASCADE`. Other columns are `data_label`, `encrypted_data`,
`encryption_nonce`, `encryption_salt`, and `created_at`. `(user_id,
data_label)` is unique. The application reads and writes this table for all
`/secure` routes.

### `date_overrides`

`id` is the primary key and `(date, group_id)` is unique. Columns are `date`,
`mode`, `reason`, `replace_weekday`, `recover_from_date`, `group_id`,
`group_name`, `is_active`, `source`, `updated_by`, `created_at`, and
`updated_at`. `recover_from_date` is added at initialization to older schemas
that predate date-based recovery.

### `date_override_periods`

`id` is the primary key. `override_id` references `date_overrides(id)` with
`ON DELETE CASCADE`; other columns are `period_index`, `start_time`,
`end_time`, and `created_at`. No uniqueness constraint is declared for period
rows because each upsert deletes child rows first.

### `date_override_removed_periods`

`id` is the primary key. `override_id` references `date_overrides(id)` with
`ON DELETE CASCADE`; columns are `period_index` and `created_at`.
`(override_id, period_index)` is unique.

### `exam_thesis_documents`

`id` is the primary key. Columns are `document_type`, `academic_start`,
`academic_end`, `semester`, nullable `exam_study_year`, `source_url`,
`filename`, nullable `etag`, nullable `last_modified`, `payload_json`,
`created_at`, and `updated_at`. The application currently enforces the
logical document identity in Python (`document_type`, academic years,
semester, and study year); no database unique constraint is declared.

### Legacy migration tables

The one-time migration recognizes legacy `recovery_days` with columns
`id`, `date`, `reason`, `replace_day`, `group_id`, `group_name`, `is_active`,
and `created_at`, plus `recovery_periods` with `id`, `recovery_day_id`,
`source_day`, `period`, `target_period`, `start_time`, and `end_time`.
`recovery_periods.recovery_day_id` is read as the parent identifier. These
tables are not created by the current code; if present and the canonical
table is empty, rows are copied into `date_overrides` and
`date_override_periods` with `source='legacy_migration'` and
`updated_by='system'`. The migration is skipped when either legacy table is
absent or canonical overrides already contain rows.

## SQLite/PostgreSQL differences

- IDs use `INTEGER PRIMARY KEY AUTOINCREMENT` in SQLite and `SERIAL PRIMARY
  KEY` in PostgreSQL.
- SQLite uses the project cursor wrapper to translate `%s` placeholders to `?`,
  returns `lastrowid`, and enables `PRAGMA foreign_keys=ON`.
- PostgreSQL uses psycopg2 `RealDictCursor`, `RETURNING`, and server-side
  timestamps.
- SQLite schema introspection uses `PRAGMA table_info`; PostgreSQL uses
  `information_schema`.
- Boolean, date, and timestamp storage/returned Python types may differ.
- Current initialization uses `CREATE TABLE IF NOT EXISTS` for all canonical
  tables and an `ALTER TABLE` for `recover_from_date`; it does not create
  explicit secondary indexes.

## Development fixture

[`tests/fixtures/sanitized_dev.sql`](../python-implementation/tests/fixtures/sanitized_dev.sql)
contains schema-only/sample rows with fake emails, hashes, document metadata,
and non-sensitive schedule payloads. It contains no production credentials,
tokens, ciphertext, or live user data.

Create a disposable database:

```bash
export DB_ENGINE=sqlite SQLITE_PATH=/tmp/planneriti-dev.db
sqlite3 "$SQLITE_PATH" < python-implementation/tests/fixtures/sanitized_dev.sql
```

## Backup and restoration

1. Stop writers or put the service in maintenance mode.
2. SQLite: `sqlite3 "$SQLITE_PATH" ".backup '/safe/path/planneriti-YYYYMMDD.db'"`.
3. PostgreSQL: `pg_dump --format=custom --file=planneriti-YYYYMMDD.dump "$DB_NAME"`.
4. Encrypt and access-control the backup; never commit it.
5. Restore SQLite to a new path with `cp` or `sqlite3 new.db ".restore backup.db"`.
6. Restore PostgreSQL with `createdb "$DB_NAME"` followed by
   `pg_restore --clean --if-exists --dbname="$DB_NAME" backup.dump`.
7. Run schema smoke tests and representative golden tests against the restored
   disposable database before switching application configuration.
