use sqlx::{Pool, Postgres, QueryBuilder, Sqlite};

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

// todo: return the domain struct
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

macro_rules! impl_document_repository {
  ($database:ty) => {
    impl ExamThesisDocumentsRepository for Pool<$database> {
      async fn get_document_by_id(
        &self,
        id: i64,
      ) -> DatabaseResult<Option<ExamThesisDocumentsRow>> {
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
          .fetch_optional(self)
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
        let mut query = QueryBuilder::<$database>::new(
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
            .fetch_optional(self)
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
        let mut query = QueryBuilder::<$database>::new(
          r#"
          SELECT academic_start, academic_end, semester, exam_study_year,
                 source_url, filename, updated_at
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
            .fetch_all(self)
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
        let mut query = QueryBuilder::<$database>::new(
          "SELECT id FROM exam_thesis_documents WHERE document_type = ",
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

        Ok(query.build_query_scalar().fetch_optional(self).await?)
      }

      async fn upsert_historic_document(
        &self,
        document: &HistoricDocumentInput<'_>,
      ) -> DatabaseResult<i64> {
        if let Some(id) = self
          .find_historic_document(
            document.document_type,
            document.academic_start,
            document.academic_end,
            document.semester,
            document.exam_study_year,
          )
          .await?
        {
          sqlx::query(
            r#"
            UPDATE exam_thesis_documents
            SET source_url = $1, filename = $2, etag = $3, last_modified = $4,
                payload_json = $5, updated_at = CURRENT_TIMESTAMP
            WHERE id = $6
            "#,
          )
          .bind(document.source_url)
          .bind(document.filename)
          .bind(document.etag)
          .bind(document.last_modified)
          .bind(document.payload_json)
          .bind(id)
          .execute(self)
          .await?;
          return Ok(id);
        }

        if let Some(id) = sqlx::query_scalar(
          r#"
            INSERT INTO exam_thesis_documents (
              document_type, academic_start, academic_end, semester,
              exam_study_year, source_url, filename, etag, last_modified,
              payload_json
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            ON CONFLICT DO NOTHING
            RETURNING id
          "#,
        )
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
        .fetch_optional(self)
        .await?
        {
          return Ok(id);
        }

        let id = self
          .find_historic_document(
            document.document_type,
            document.academic_start,
            document.academic_end,
            document.semester,
            document.exam_study_year,
          )
          .await?
          .ok_or_else(|| crate::db::DatabaseError::Query {
            source: sqlx::Error::RowNotFound,
          })?;

        sqlx::query(
          r#"
          UPDATE exam_thesis_documents
          SET source_url = $1, filename = $2, etag = $3, last_modified = $4,
              payload_json = $5, updated_at = CURRENT_TIMESTAMP
          WHERE id = $6
          "#,
        )
        .bind(document.source_url)
        .bind(document.filename)
        .bind(document.etag)
        .bind(document.last_modified)
        .bind(document.payload_json)
        .bind(id)
        .execute(self)
        .await?;

        Ok(id)
      }

      async fn delete_document_by_id(&self, id: i64) -> DatabaseResult<u64> {
        Ok(
          sqlx::query("DELETE FROM exam_thesis_documents WHERE id = $1")
            .bind(id)
            .execute(self)
            .await?
            .rows_affected(),
        )
      }
    }
  };
}

fn append_exam_year_filter<DB: sqlx::Database>(
  query: &mut QueryBuilder<DB>,
  exam_study_year: Option<i32>,
) where
  for<'q> i32: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
{
  match exam_study_year {
    Some(year) => {
      query.push(" AND exam_study_year = ").push_bind(year);
    }
    None => {
      query.push(" AND exam_study_year IS NULL");
    }
  }
}

impl_document_repository!(Postgres);
impl_document_repository!(Sqlite);

impl ExamThesisDocumentsRepository for Database {
  async fn get_document_by_id(&self, id: i64) -> DatabaseResult<Option<ExamThesisDocumentsRow>> {
    match self {
      Self::Postgres(pool) => pool.get_document_by_id(id).await,
      Self::SQLite(pool) => pool.get_document_by_id(id).await,
    }
  }

  async fn find_latest_historic_document(
    &self,
    document_type: &str,
    academic_start: i32,
    academic_end: i32,
    semester: &str,
    exam_study_year: Option<i32>,
  ) -> DatabaseResult<Option<ExamThesisDocumentsRow>> {
    match self {
      Self::Postgres(pool) => {
        pool
          .find_latest_historic_document(
            document_type,
            academic_start,
            academic_end,
            semester,
            exam_study_year,
          )
          .await
      }
      Self::SQLite(pool) => {
        pool
          .find_latest_historic_document(
            document_type,
            academic_start,
            academic_end,
            semester,
            exam_study_year,
          )
          .await
      }
    }
  }

  async fn list_historic_documents(
    &self,
    document_type: &str,
    exam_study_year: Option<i32>,
    limit: i32,
    include_json_payload: bool,
  ) -> DatabaseResult<Vec<HistoricDocument>> {
    match self {
      Self::Postgres(pool) => {
        pool
          .list_historic_documents(document_type, exam_study_year, limit, include_json_payload)
          .await
      }
      Self::SQLite(pool) => {
        pool
          .list_historic_documents(document_type, exam_study_year, limit, include_json_payload)
          .await
      }
    }
  }

  async fn find_historic_document(
    &self,
    document_type: &str,
    academic_start: i32,
    academic_end: i32,
    semester: &str,
    exam_study_year: Option<i32>,
  ) -> DatabaseResult<Option<i64>> {
    match self {
      Self::Postgres(pool) => {
        pool
          .find_historic_document(
            document_type,
            academic_start,
            academic_end,
            semester,
            exam_study_year,
          )
          .await
      }
      Self::SQLite(pool) => {
        pool
          .find_historic_document(
            document_type,
            academic_start,
            academic_end,
            semester,
            exam_study_year,
          )
          .await
      }
    }
  }

  async fn upsert_historic_document(
    &self,
    document: &HistoricDocumentInput<'_>,
  ) -> DatabaseResult<i64> {
    match self {
      Self::Postgres(pool) => pool.upsert_historic_document(document).await,
      Self::SQLite(pool) => pool.upsert_historic_document(document).await,
    }
  }

  async fn delete_document_by_id(&self, id: i64) -> DatabaseResult<u64> {
    match self {
      Self::Postgres(pool) => pool.delete_document_by_id(id).await,
      Self::SQLite(pool) => pool.delete_document_by_id(id).await,
    }
  }
}
