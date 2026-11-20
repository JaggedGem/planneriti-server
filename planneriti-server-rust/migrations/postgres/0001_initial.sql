CREATE TABLE IF NOT EXISTS users (
  id BIGSERIAL PRIMARY KEY,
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
  id BIGSERIAL PRIMARY KEY,
  user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  data_label VARCHAR(50) NOT NULL,
  encrypted_data TEXT NOT NULL,
  encryption_nonce VARCHAR(64) NOT NULL,
  encryption_salt VARCHAR(64) NOT NULL,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  UNIQUE(user_id, data_label)
);

CREATE TABLE IF NOT EXISTS date_overrides (
  id BIGSERIAL PRIMARY KEY,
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
  id BIGSERIAL PRIMARY KEY,
  override_id BIGINT REFERENCES date_overrides(id) ON DELETE CASCADE,
  period_index INTEGER NOT NULL,
  start_time TIME NOT NULL,
  end_time TIME NOT NULL,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS date_override_removed_periods (
  id BIGSERIAL PRIMARY KEY,
  override_id BIGINT REFERENCES date_overrides(id) ON DELETE CASCADE,
  period_index INTEGER NOT NULL,
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  UNIQUE(override_id, period_index)
);

CREATE TABLE IF NOT EXISTS exam_thesis_documents (
  id BIGSERIAL PRIMARY KEY,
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
  schedule_id SMALLINT NOT NULL REFERENCES default_schedule(id) ON DELETE CASCADE,
  number INTEGER NOT NULL,
  start_time TIME NOT NULL,
  end_time TIME NOT NULL,
  UNIQUE(schedule_id, number),
  CHECK(number >= 0),
  CHECK(start_time < end_time)
);
