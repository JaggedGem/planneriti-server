DELETE FROM date_overrides
WHERE id NOT IN (
  SELECT MAX(id)
  FROM date_overrides
  GROUP BY date
);

CREATE TABLE date_overrides_new (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  date DATE NOT NULL UNIQUE,
  mode VARCHAR(32) NOT NULL,
  reason TEXT DEFAULT '',
  replace_weekday VARCHAR(16),
  recover_from_date DATE,
  is_active BOOLEAN DEFAULT TRUE,
  source VARCHAR(32) DEFAULT 'manual',
  updated_by VARCHAR(128) DEFAULT 'admin',
  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

INSERT INTO date_overrides_new (
  id, date, mode, reason, replace_weekday, recover_from_date,
  is_active, source, updated_by, created_at, updated_at
)
SELECT
  id, date, mode, reason, replace_weekday, recover_from_date,
  is_active, source, updated_by, created_at, updated_at
FROM date_overrides;

DROP TABLE date_overrides;
ALTER TABLE date_overrides_new RENAME TO date_overrides;
