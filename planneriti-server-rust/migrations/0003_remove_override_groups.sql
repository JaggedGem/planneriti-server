DELETE FROM date_overrides
WHERE id NOT IN (
  SELECT MAX(id)
  FROM date_overrides
  GROUP BY date
);

ALTER TABLE date_overrides
  DROP COLUMN IF EXISTS group_id,
  DROP COLUMN IF EXISTS group_name;

ALTER TABLE date_overrides
  ADD CONSTRAINT date_overrides_date_key UNIQUE (date);
