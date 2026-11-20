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
