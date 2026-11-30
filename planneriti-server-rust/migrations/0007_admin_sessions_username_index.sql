-- Speeds up the active-session cap enforcement in `AdminSessionRepository::create`,
-- which scans a username's non-revoked sessions ordered by `last_used_at`.

CREATE INDEX IF NOT EXISTS idx_admin_sessions_username_revoked_lastused
ON admin_sessions(username, revoked_at, last_used_at);
