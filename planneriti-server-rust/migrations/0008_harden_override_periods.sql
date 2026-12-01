UPDATE date_overrides
SET created_at = COALESCE(created_at, CURRENT_TIMESTAMP),
    updated_at = COALESCE(updated_at, CURRENT_TIMESTAMP);

UPDATE date_override_periods
SET created_at = COALESCE(created_at, CURRENT_TIMESTAMP);

UPDATE date_override_removed_periods
SET created_at = COALESCE(created_at, CURRENT_TIMESTAMP);

ALTER TABLE date_overrides
  ALTER COLUMN created_at TYPE TIMESTAMPTZ USING created_at AT TIME ZONE 'UTC',
  ALTER COLUMN created_at SET NOT NULL,
  ALTER COLUMN created_at SET DEFAULT NOW(),
  ALTER COLUMN updated_at TYPE TIMESTAMPTZ USING updated_at AT TIME ZONE 'UTC',
  ALTER COLUMN updated_at SET NOT NULL,
  ALTER COLUMN updated_at SET DEFAULT NOW();

ALTER TABLE date_override_periods
  ALTER COLUMN override_id SET NOT NULL,
  ALTER COLUMN period_index SET NOT NULL,
  ALTER COLUMN created_at TYPE TIMESTAMPTZ USING created_at AT TIME ZONE 'UTC',
  ALTER COLUMN created_at SET NOT NULL,
  ALTER COLUMN created_at SET DEFAULT NOW(),
  ADD CONSTRAINT date_override_periods_override_id_period_index_key
    UNIQUE (override_id, period_index);

ALTER TABLE date_override_removed_periods
  ALTER COLUMN override_id SET NOT NULL,
  ALTER COLUMN period_index SET NOT NULL,
  ALTER COLUMN created_at TYPE TIMESTAMPTZ USING created_at AT TIME ZONE 'UTC',
  ALTER COLUMN created_at SET NOT NULL,
  ALTER COLUMN created_at SET DEFAULT NOW();
