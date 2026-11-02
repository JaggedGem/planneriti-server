PRAGMA foreign_keys = ON;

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
  updated_by VARCHAR(128) DEFAULT 'fixture',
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

INSERT INTO users (email, password_hash, encryption_salt, encryption_nonce, is_active, is_verified)
VALUES ('fixture@example.invalid', 'not-a-real-password-hash', 'fixture-salt', 'fixture-nonce', 1, 1);
INSERT INTO date_overrides (date, mode, reason, recover_from_date, group_id, source, updated_by)
VALUES ('2025-12-17', 'recover_day', 'fixture recovery', '2025-12-16', '', 'fixture', 'fixture');
INSERT INTO date_override_removed_periods (override_id, period_index)
VALUES ((SELECT id FROM date_overrides WHERE date='2025-12-17' AND group_id=''), 4);
INSERT INTO exam_thesis_documents
  (document_type, academic_start, academic_end, semester, exam_study_year, source_url, filename, payload_json)
VALUES
  ('thesis', 2025, 2026, 'sem2', NULL, 'https://example.invalid/thesis.pdf',
   'fixture-thesis.pdf', '{"document":{"filename":"fixture-thesis.pdf"},"events":[]}');
