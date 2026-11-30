CREATE TABLE IF NOT EXISTS admin_sessions (
  id UUID PRIMARY KEY,
  username TEXT NOT NULL,
  token_hash TEXT NOT NULL,
  created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  last_used_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  revoked_at TIMESTAMP
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_admin_sessions_token_hash
ON admin_sessions(token_hash);
