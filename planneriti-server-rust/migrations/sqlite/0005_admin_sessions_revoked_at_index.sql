CREATE INDEX IF NOT EXISTS idx_admin_sessions_revoked_at
ON admin_sessions(revoked_at);
