ALTER TABLE date_override_periods
  ALTER COLUMN start_time TYPE TIME USING start_time::TIME,
  ALTER COLUMN end_time   TYPE TIME USING end_time::TIME;

ALTER TABLE schedule_periods
  ALTER COLUMN start_time TYPE TIME USING start_time::TIME,
  ALTER COLUMN end_time   TYPE TIME USING end_time::TIME;
