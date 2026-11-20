ALTER TABLE date_overrides
  ADD COLUMN IF NOT EXISTS recover_from_date DATE;

ALTER TABLE users ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE user_encrypted_data
  ALTER COLUMN id TYPE BIGINT USING id::BIGINT,
  ALTER COLUMN user_id TYPE BIGINT USING user_id::BIGINT;
ALTER TABLE date_overrides ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE date_override_periods
  ALTER COLUMN id TYPE BIGINT USING id::BIGINT,
  ALTER COLUMN override_id TYPE BIGINT USING override_id::BIGINT;
ALTER TABLE date_override_removed_periods
  ALTER COLUMN id TYPE BIGINT USING id::BIGINT,
  ALTER COLUMN override_id TYPE BIGINT USING override_id::BIGINT;
ALTER TABLE exam_thesis_documents
  ALTER COLUMN id TYPE BIGINT USING id::BIGINT;

ALTER TABLE schedule_periods
  ALTER COLUMN number TYPE INTEGER
  USING number::INTEGER;

DO $$
BEGIN
  IF EXISTS (
    SELECT 1
    FROM pg_constraint
    WHERE conrelid = 'schedule_periods'::regclass
      AND conname = 'schedule_periods_number_check'
      AND pg_get_constraintdef(oid) ILIKE '%number > 0%'
  ) THEN
    ALTER TABLE schedule_periods
      DROP CONSTRAINT schedule_periods_number_check;
    UPDATE schedule_periods SET number = number - 1;
    ALTER TABLE schedule_periods
      ADD CONSTRAINT schedule_periods_number_check CHECK (number >= 0);
  END IF;
END $$;

CREATE UNIQUE INDEX IF NOT EXISTS idx_exam_thesis_documents_identity
ON exam_thesis_documents (
  document_type, academic_start, academic_end, semester, exam_study_year
)
WHERE exam_study_year IS NOT NULL;

CREATE UNIQUE INDEX IF NOT EXISTS idx_exam_thesis_documents_identity_null_year
ON exam_thesis_documents (
  document_type, academic_start, academic_end, semester
)
WHERE exam_study_year IS NULL;

CREATE INDEX IF NOT EXISTS idx_schedule_periods_schedule_id
ON schedule_periods(schedule_id);
