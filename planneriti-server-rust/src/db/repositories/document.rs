use sqlx::{Pool, Postgres, QueryBuilder, Sqlite};

use crate::db::{
  Database, DatabaseResult,
  models::document::{ExamThesisDocumentsRow, HistoricDocument},
};

pub trait ExamThesisDocumentsRepository {
  // todo: update document_type from string to enum
  // todo: update semester from string to int
  fn find_latest_historic_document(
    &self,
    document_type: &str,
    academic_start: i32,
    academic_end: i32,
    semester: &str,
    exam_academic_year: Option<i16>,
  ) -> impl Future<Output = DatabaseResult<Option<ExamThesisDocumentsRow>>> + Send;

  fn list_historic_documents(
    &self,
    document_type: &str,
    exam_study_year: Option<i16>,
    limit: i32,
    include_json_payload: bool,
  ) -> impl Future<Output = DatabaseResult<Vec<HistoricDocument>>> + Send;

  fn find_historic_document(
    &self,
    document_type: &str,
    academic_start: i32,
    academic_end: i32,
    semester: &str,
    exam_academic_year: Option<i16>,
  ) -> impl Future<Output = DatabaseResult<Option<i64>>> + Send;
}

impl ExamThesisDocumentsRepository for Pool<Postgres> {
  async fn find_latest_historic_document(
    &self,
    document_type: &str,
    academic_start: i32,
    academic_end: i32,
    semester: &str,
    exam_academic_year: Option<i16>,
  ) -> DatabaseResult<Option<ExamThesisDocumentsRow>> {
    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      SELECT *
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

    if let Some(year) = exam_academic_year {
      query.push(" AND exam_study_year = ").push_bind(year);
    } else {
      query.push(" AND exam_study_year IS NULL");
    }

    query.push(" ORDER BY updated_at DESC LIMIT 1");

    let document = query
      .build_query_as::<ExamThesisDocumentsRow>()
      .fetch_optional(self)
      .await?;

    Ok(document)
  }

  async fn list_historic_documents(
    &self,
    document_type: &str,
    exam_study_year: Option<i16>,
    limit: i32,
    include_json_payload: bool,
  ) -> DatabaseResult<Vec<HistoricDocument>> {
    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      SELECT academic_start, academic_end, semester, exam_study_year,
                   source_url, filename, updated_at
    "#,
    );

    if include_json_payload {
      query.push(", payload_json");
    } else {
      query.push(", NULL as payload_json");
    }

    query.push(
      r#" FROM exam_thesis_documents
            WHERE document_type = "#,
    );

    query.push_bind(document_type);

    if let Some(year) = exam_study_year {
      query.push(" AND exam_study_year = ").push_bind(year);
    }

    query
      .push(
        r#" ORDER BY academic_start DESC, academic_end DESC, updated_at DESC
            LIMIT "#,
      )
      .push_bind(limit);

    let document = query
      .build_query_as::<HistoricDocument>()
      .fetch_all(self)
      .await?;

    Ok(document)
  }

  async fn find_historic_document(
    &self,
    document_type: &str,
    academic_start: i32,
    academic_end: i32,
    semester: &str,
    exam_academic_year: Option<i16>,
  ) -> DatabaseResult<Option<i64>> {
    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      SELECT id FROM exam_thesis_documents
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

    if let Some(year) = exam_academic_year {
      query.push(" AND exam_study_year = ").push_bind(year);
    } else {
      query.push(" AND exam_study_year IS NULL");
    }

    let document_id: Option<i64> = query.build_query_scalar().fetch_optional(self).await?;

    Ok(document_id)
  }
}

impl ExamThesisDocumentsRepository for Pool<Sqlite> {
  async fn find_latest_historic_document(
    &self,
    document_type: &str,
    academic_start: i32,
    academic_end: i32,
    semester: &str,
    exam_academic_year: Option<i16>,
  ) -> DatabaseResult<Option<ExamThesisDocumentsRow>> {
    let mut query = QueryBuilder::<Sqlite>::new(
      r#"
      SELECT *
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

    if let Some(year) = exam_academic_year {
      query.push(" AND exam_study_year = ").push_bind(year);
    } else {
      query.push(" AND exam_study_year IS NULL");
    }

    query.push(" ORDER BY updated_at DESC LIMIT 1");

    let document = query
      .build_query_as::<ExamThesisDocumentsRow>()
      .fetch_optional(self)
      .await?;

    Ok(document)
  }

  async fn list_historic_documents(
    &self,
    document_type: &str,
    exam_study_year: Option<i16>,
    limit: i32,
    include_json_payload: bool,
  ) -> DatabaseResult<Vec<HistoricDocument>> {
    let mut query = QueryBuilder::<Sqlite>::new(
      r#"
      SELECT academic_start, academic_end, semester, exam_study_year,
                   source_url, filename, updated_at
    "#,
    );

    if include_json_payload {
      query.push(", payload_json");
    } else {
      query.push(", NULL as payload_json");
    }

    query.push(
      r#" FROM exam_thesis_documents
            WHERE document_type = "#,
    );

    query.push_bind(document_type);

    if let Some(year) = exam_study_year {
      query.push(" AND exam_study_year = ").push_bind(year);
    }

    query
      .push(
        r#" ORDER BY academic_start DESC, academic_end DESC, updated_at DESC
            LIMIT "#,
      )
      .push_bind(limit);

    let document = query
      .build_query_as::<HistoricDocument>()
      .fetch_all(self)
      .await?;

    Ok(document)
  }

  async fn find_historic_document(
    &self,
    document_type: &str,
    academic_start: i32,
    academic_end: i32,
    semester: &str,
    exam_academic_year: Option<i16>,
  ) -> DatabaseResult<Option<i64>> {
    let mut query = QueryBuilder::<Sqlite>::new(
      r#"
      SELECT id FROM exam_thesis_documents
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

    if let Some(year) = exam_academic_year {
      query.push(" AND exam_study_year = ").push_bind(year);
    } else {
      query.push(" AND exam_study_year IS NULL");
    }

    let document_id: Option<i64> = query.build_query_scalar().fetch_optional(self).await?;

    Ok(document_id)
  }
}

impl ExamThesisDocumentsRepository for Database {
  async fn find_latest_historic_document(
    &self,
    document_type: &str,
    academic_start: i32,
    academic_end: i32,
    semester: &str,
    exam_academic_year: Option<i16>,
  ) -> DatabaseResult<Option<ExamThesisDocumentsRow>> {
    match self {
      Database::Postgres(pool) => {
        pool
          .find_latest_historic_document(
            document_type,
            academic_start,
            academic_end,
            semester,
            exam_academic_year,
          )
          .await
      }

      Database::SQLite(pool) => {
        pool
          .find_latest_historic_document(
            document_type,
            academic_start,
            academic_end,
            semester,
            exam_academic_year,
          )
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
    exam_academic_year: Option<i16>,
  ) -> DatabaseResult<Option<i64>> {
    match self {
      Database::Postgres(pool) => {
        pool
          .find_historic_document(
            document_type,
            academic_start,
            academic_end,
            semester,
            exam_academic_year,
          )
          .await
      }

      Database::SQLite(pool) => {
        pool
          .find_historic_document(
            document_type,
            academic_start,
            academic_end,
            semester,
            exam_academic_year,
          )
          .await
      }
    }
  }

  async fn list_historic_documents(
    &self,
    document_type: &str,
    exam_study_year: Option<i16>,
    limit: i32,
    include_json_payload: bool,
  ) -> DatabaseResult<Vec<HistoricDocument>> {
    match self {
      Database::Postgres(pool) => {
        pool
          .list_historic_documents(document_type, exam_study_year, limit, include_json_payload)
          .await
      }

      Database::SQLite(pool) => {
        pool
          .list_historic_documents(document_type, exam_study_year, limit, include_json_payload)
          .await
      }
    }
  }
}
