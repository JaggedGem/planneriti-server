use sqlx::{Pool, Postgres, QueryBuilder, Sqlite};

use crate::db::{Database, DatabaseResult, models::encrypted_data::EncryptedDataLabelAndData};

pub trait EncryptedDataRepository {
  fn get_encrypted_data_id_by_data_label(
    &self,
    user_id: i64,
    data_label: &str,
  ) -> impl Future<Output = DatabaseResult<Option<i64>>> + Send;

  fn get_encrypted_data_by_id(
    &self,
    id: i64,
  ) -> impl Future<Output = DatabaseResult<Option<EncryptedDataLabelAndData>>> + Send;

  fn get_encrypted_data_for_user_id(
    &self,
    user_id: i64,
  ) -> impl Future<Output = DatabaseResult<Vec<EncryptedDataLabelAndData>>> + Send;
}

impl EncryptedDataRepository for Pool<Postgres> {
  async fn get_encrypted_data_id_by_data_label(
    &self,
    user_id: i64,
    data_label: &str,
  ) -> DatabaseResult<Option<i64>> {
    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      SELECT id FROM user_encrypted_data 
            WHERE user_id = 
    "#,
    );

    query.push_bind(user_id);

    query.push(" AND data_label = ").push_bind(data_label);

    let id: Option<i64> = query.build_query_scalar().fetch_optional(self).await?;

    Ok(id)
  }

  async fn get_encrypted_data_for_user_id(
    &self,
    user_id: i64,
  ) -> DatabaseResult<Vec<EncryptedDataLabelAndData>> {
    let mut query = QueryBuilder::<Postgres>::new(
      r#"
        SELECT id, data_label, created_at
            FROM user_encrypted_data
            WHERE user_id = 
      "#,
    );

    query.push_bind(user_id);

    query.push(" ORDER BY created_at DESC");

    let data = query
      .build_query_as::<EncryptedDataLabelAndData>()
      .fetch_all(self)
      .await?;

    Ok(data)
  }

  async fn get_encrypted_data_by_id(
    &self,
    id: i64,
  ) -> DatabaseResult<Option<EncryptedDataLabelAndData>> {
    let mut query = QueryBuilder::<Postgres>::new(
      r#"SELECT id, data_label, created_at FROM user_encrypted_data WHERE id = "#,
    );

    query.push_bind(id);

    let data = query
      .build_query_as::<EncryptedDataLabelAndData>()
      .fetch_optional(self)
      .await?;

    Ok(data)
  }
}

impl EncryptedDataRepository for Pool<Sqlite> {
  async fn get_encrypted_data_id_by_data_label(
    &self,
    user_id: i64,
    data_label: &str,
  ) -> DatabaseResult<Option<i64>> {
    let mut query = QueryBuilder::<Sqlite>::new(
      r#"
      SELECT id FROM user_encrypted_data 
            WHERE user_id = 
    "#,
    );

    query.push_bind(user_id);

    query.push(" AND data_label = ").push_bind(data_label);

    let id: Option<i64> = query.build_query_scalar().fetch_optional(self).await?;

    Ok(id)
  }

  async fn get_encrypted_data_for_user_id(
    &self,
    user_id: i64,
  ) -> DatabaseResult<Vec<EncryptedDataLabelAndData>> {
    let mut query = QueryBuilder::<Sqlite>::new(
      r#"
        SELECT id, data_label, created_at
            FROM user_encrypted_data
            WHERE user_id = 
      "#,
    );

    query.push_bind(user_id);

    query.push(" ORDER BY created_at DESC");

    let data = query
      .build_query_as::<EncryptedDataLabelAndData>()
      .fetch_all(self)
      .await?;

    Ok(data)
  }

  async fn get_encrypted_data_by_id(
    &self,
    id: i64,
  ) -> DatabaseResult<Option<EncryptedDataLabelAndData>> {
    let mut query = QueryBuilder::<Sqlite>::new(
      r#"SELECT id, data_label, created_at FROM user_encrypted_data WHERE id = "#,
    );

    query.push_bind(id);

    let data = query
      .build_query_as::<EncryptedDataLabelAndData>()
      .fetch_optional(self)
      .await?;

    Ok(data)
  }
}

impl EncryptedDataRepository for Database {
  async fn get_encrypted_data_by_id(
    &self,
    id: i64,
  ) -> DatabaseResult<Option<EncryptedDataLabelAndData>> {
    match self {
      Self::Postgres(pool) => pool.get_encrypted_data_by_id(id).await,
      Self::SQLite(pool) => pool.get_encrypted_data_by_id(id).await,
    }
  }

  async fn get_encrypted_data_for_user_id(
    &self,
    user_id: i64,
  ) -> DatabaseResult<Vec<EncryptedDataLabelAndData>> {
    match self {
      Self::Postgres(pool) => pool.get_encrypted_data_for_user_id(user_id).await,
      Self::SQLite(pool) => pool.get_encrypted_data_for_user_id(user_id).await,
    }
  }

  async fn get_encrypted_data_id_by_data_label(
    &self,
    user_id: i64,
    data_label: &str,
  ) -> DatabaseResult<Option<i64>> {
    match self {
      Self::Postgres(pool) => {
        pool
          .get_encrypted_data_id_by_data_label(user_id, data_label)
          .await
      }
      Self::SQLite(pool) => {
        pool
          .get_encrypted_data_id_by_data_label(user_id, data_label)
          .await
      }
    }
  }
}
