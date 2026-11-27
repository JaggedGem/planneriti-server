-- Migration 0005 declared a UUID primary key and timezone-naive TIMESTAMP
-- columns. The shared admin-session repository binds/reads the id as TEXT and
-- the timestamps as `chrono::DateTime<Utc>` (which SQLx maps to TIMESTAMPTZ), so
-- align the physical schema with it. Values were always written as UTC.
ALTER TABLE admin_sessions
  ALTER COLUMN id TYPE TEXT USING id::text,
  ALTER COLUMN created_at TYPE TIMESTAMPTZ USING created_at AT TIME ZONE 'UTC',
  ALTER COLUMN last_used_at TYPE TIMESTAMPTZ USING last_used_at AT TIME ZONE 'UTC',
  ALTER COLUMN revoked_at TYPE TIMESTAMPTZ USING revoked_at AT TIME ZONE 'UTC';

CREATE INDEX IF NOT EXISTS idx_admin_sessions_revoked_at
ON admin_sessions(revoked_at);
