use chrono::NaiveDateTime;

#[derive(Debug, sqlx::FromRow)]
pub struct ExamThesisDocumentsRow {
  pub id: i64,

  // todo: use enum maybe
  pub document_type: String,

  // todo: rethink data types
  pub academic_start: i32,
  pub academic_end: i32,
  pub semester: String,
  // end-todo
  pub exam_study_year: i32,
  pub source_url: String,
  pub filename: String,
  pub etag: String,
  pub last_modified: Option<String>,

  // todo: eventually use dedicated deserializable struct
  pub payload_json: String,
  // end-todo
  pub created_at: NaiveDateTime,
  pub updated_at: NaiveDateTime,
}

#[derive(Debug, sqlx::FromRow)]
pub struct HistoricDocument {
  pub academic_start: i32,
  pub academic_end: i32,
  pub semester: String,
  pub source_url: String,
  pub filename: String,
  pub updated_at: NaiveDateTime,
  pub payload_json: Option<String>,
}
