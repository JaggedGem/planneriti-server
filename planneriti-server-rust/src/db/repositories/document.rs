use sqlx::{Postgres, QueryBuilder};

use crate::db::{
  Database, DatabaseResult,
  models::document::{ExamThesisDocumentsRow, HistoricDocument},
};

pub struct HistoricDocumentInput<'a> {
  pub document_type: &'a str,
  pub academic_start: i32,
  pub academic_end: i32,
  pub semester: &'a str,
  pub exam_study_year: Option<i32>,
  pub source_url: &'a str,
  pub filename: &'a str,
  pub etag: Option<&'a str>,
  pub last_modified: Option<&'a str>,
  pub payload_json: &'a str,
}

pub trait ExamThesisDocumentsRepository {
  fn get_document_by_id(
    &self,
    id: i64,
  ) -> impl Future<Output = DatabaseResult<Option<ExamThesisDocumentsRow>>> + Send;

  fn find_latest_historic_document(
    &self,
    document_type: &str,
    academic_start: i32,
    academic_end: i32,
    semester: &str,
    exam_study_year: Option<i32>,
  ) -> impl Future<Output = DatabaseResult<Option<ExamThesisDocumentsRow>>> + Send;

  fn list_historic_documents(
    &self,
    document_type: &str,
    exam_study_year: Option<i32>,
    limit: i32,
    include_json_payload: bool,
  ) -> impl Future<Output = DatabaseResult<Vec<HistoricDocument>>> + Send;

  fn find_historic_document(
    &self,
    document_type: &str,
    academic_start: i32,
    academic_end: i32,
    semester: &str,
    exam_study_year: Option<i32>,
  ) -> impl Future<Output = DatabaseResult<Option<i64>>> + Send;

  fn upsert_historic_document(
    &self,
    document: &HistoricDocumentInput<'_>,
  ) -> impl Future<Output = DatabaseResult<i64>> + Send;

  fn delete_document_by_id(&self, id: i64) -> impl Future<Output = DatabaseResult<u64>> + Send;
}

impl ExamThesisDocumentsRepository for Database {
  async fn get_document_by_id(&self, id: i64) -> DatabaseResult<Option<ExamThesisDocumentsRow>> {
    Ok(
      sqlx::query_as(
        r#"
        SELECT id, document_type, academic_start, academic_end, semester,
               exam_study_year, source_url, filename, etag, last_modified,
               payload_json, created_at, updated_at
        FROM exam_thesis_documents
        WHERE id = $1
        "#,
      )
      .bind(id)
      .fetch_optional(&self.0)
      .await?,
    )
  }

  async fn find_latest_historic_document(
    &self,
    document_type: &str,
    academic_start: i32,
    academic_end: i32,
    semester: &str,
    exam_study_year: Option<i32>,
  ) -> DatabaseResult<Option<ExamThesisDocumentsRow>> {
    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      SELECT id, document_type, academic_start, academic_end, semester,
             exam_study_year, source_url, filename, etag, last_modified,
             payload_json, created_at, updated_at
      FROM exam_thesis_documents
      WHERE document_type =
      "#,
    );
    query
      .push_bind(document_type)
      .push(" AND academic_start = ")
      .push_bind(academic_start)
      .push(" AND academic_end = ")
      .push_bind(academic_end)
      .push(" AND semester = ")
      .push_bind(semester);
    append_exam_year_filter(&mut query, exam_study_year);
    query.push(" ORDER BY updated_at DESC, id DESC LIMIT 1");

    Ok(
      query
        .build_query_as::<ExamThesisDocumentsRow>()
        .fetch_optional(&self.0)
        .await?,
    )
  }

  async fn list_historic_documents(
    &self,
    document_type: &str,
    exam_study_year: Option<i32>,
    limit: i32,
    include_json_payload: bool,
  ) -> DatabaseResult<Vec<HistoricDocument>> {
    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      SELECT academic_start, academic_end, semester, source_url, filename, updated_at
      "#,
    );
    if include_json_payload {
      query.push(", payload_json");
    } else {
      query.push(", NULL AS payload_json");
    }
    query
      .push(" FROM exam_thesis_documents WHERE document_type = ")
      .push_bind(document_type);
    if let Some(exam_study_year) = exam_study_year {
      query
        .push(" AND exam_study_year = ")
        .push_bind(exam_study_year);
    }
    query
      .push(" ORDER BY academic_start DESC, academic_end DESC, updated_at DESC, id DESC LIMIT ")
      .push_bind(limit);

    Ok(
      query
        .build_query_as::<HistoricDocument>()
        .fetch_all(&self.0)
        .await?,
    )
  }

  async fn find_historic_document(
    &self,
    document_type: &str,
    academic_start: i32,
    academic_end: i32,
    semester: &str,
    exam_study_year: Option<i32>,
  ) -> DatabaseResult<Option<i64>> {
    let mut query =
      QueryBuilder::<Postgres>::new("SELECT id FROM exam_thesis_documents WHERE document_type = ");
    query
      .push_bind(document_type)
      .push(" AND academic_start = ")
      .push_bind(academic_start)
      .push(" AND academic_end = ")
      .push_bind(academic_end)
      .push(" AND semester = ")
      .push_bind(semester);
    append_exam_year_filter(&mut query, exam_study_year);
    query.push(" ORDER BY updated_at DESC, id DESC LIMIT 1");

    Ok(query.build_query_scalar().fetch_optional(&self.0).await?)
  }

  async fn upsert_historic_document(
    &self,
    document: &HistoricDocumentInput<'_>,
  ) -> DatabaseResult<i64> {
    // PostgreSQL requires a separate conflict target for each partial unique index.
    let conflict_target = if document.exam_study_year.is_some() {
      "(document_type, academic_start, academic_end, semester, exam_study_year)
       WHERE exam_study_year IS NOT NULL"
    } else {
      "(document_type, academic_start, academic_end, semester)
       WHERE exam_study_year IS NULL"
    };
    let mut query = QueryBuilder::<Postgres>::new(
      "INSERT INTO exam_thesis_documents (
         document_type, academic_start, academic_end, semester, exam_study_year,
         source_url, filename, etag, last_modified, payload_json
       ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
       ON CONFLICT ",
    );
    query.push(conflict_target).push(
      " DO UPDATE
       SET source_url = excluded.source_url, filename = excluded.filename, etag = excluded.etag,
           last_modified = excluded.last_modified, payload_json = excluded.payload_json,
           updated_at = CURRENT_TIMESTAMP
       RETURNING id",
    );

    Ok(
      query
        .build_query_scalar()
        .bind(document.document_type)
        .bind(document.academic_start)
        .bind(document.academic_end)
        .bind(document.semester)
        .bind(document.exam_study_year)
        .bind(document.source_url)
        .bind(document.filename)
        .bind(document.etag)
        .bind(document.last_modified)
        .bind(document.payload_json)
        .fetch_one(&self.0)
        .await?,
    )
  }

  async fn delete_document_by_id(&self, id: i64) -> DatabaseResult<u64> {
    Ok(
      sqlx::query("DELETE FROM exam_thesis_documents WHERE id = $1")
        .bind(id)
        .execute(&self.0)
        .await?
        .rows_affected(),
    )
  }
}

fn append_exam_year_filter(query: &mut QueryBuilder<Postgres>, exam_study_year: Option<i32>) {
  match exam_study_year {
    Some(year) => {
      query.push(" AND exam_study_year = ").push_bind(year);
    }
    None => {
      query.push(" AND exam_study_year IS NULL");
    }
  }
}
