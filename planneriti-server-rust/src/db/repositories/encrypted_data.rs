use sqlx::{Pool, Postgres, QueryBuilder, Sqlite};

use crate::db::{
  Database, DatabaseResult,
  models::encrypted_data::{EncryptedDataLabelAndData, EncryptedDataRow},
};

// todo: return the domain struct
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

  fn get_encrypted_data_row_by_id(
    &self,
    id: i64,
  ) -> impl Future<Output = DatabaseResult<Option<EncryptedDataRow>>> + Send;

  fn get_encrypted_data_by_user_and_label(
    &self,
    user_id: i64,
    data_label: &str,
  ) -> impl Future<Output = DatabaseResult<Option<EncryptedDataRow>>> + Send;

  fn get_encrypted_data_for_user_id(
    &self,
    user_id: i64,
  ) -> impl Future<Output = DatabaseResult<Vec<EncryptedDataLabelAndData>>> + Send;

  fn insert_encrypted_data(
    &self,
    user_id: i64,
    data_label: &str,
    encrypted_data: &str,
    encryption_nonce: &str,
    encryption_salt: &str,
  ) -> impl Future<Output = DatabaseResult<i64>> + Send;

  fn update_encrypted_data(
    &self,
    id: i64,
    user_id: i64,
    encrypted_data: &str,
    encryption_nonce: &str,
    encryption_salt: &str,
  ) -> impl Future<Output = DatabaseResult<u64>> + Send;

  fn delete_encrypted_data(
    &self,
    user_id: i64,
    data_label: &str,
  ) -> impl Future<Output = DatabaseResult<u64>> + Send;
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

  async fn get_encrypted_data_row_by_id(
    &self,
    id: i64,
  ) -> DatabaseResult<Option<EncryptedDataRow>> {
    Ok(
      sqlx::query_as(
        "SELECT id, user_id, data_label, encrypted_data, encryption_nonce, encryption_salt, created_at
         FROM user_encrypted_data WHERE id = $1",
      )
      .bind(id)
      .fetch_optional(self)
      .await?,
    )
  }

  async fn get_encrypted_data_by_user_and_label(
    &self,
    user_id: i64,
    data_label: &str,
  ) -> DatabaseResult<Option<EncryptedDataRow>> {
    Ok(
      sqlx::query_as(
        "SELECT id, user_id, data_label, encrypted_data, encryption_nonce, encryption_salt, created_at
         FROM user_encrypted_data WHERE user_id = $1 AND data_label = $2",
      )
      .bind(user_id)
      .bind(data_label)
      .fetch_optional(self)
      .await?,
    )
  }

  async fn insert_encrypted_data(
    &self,
    user_id: i64,
    data_label: &str,
    encrypted_data: &str,
    encryption_nonce: &str,
    encryption_salt: &str,
  ) -> DatabaseResult<i64> {
    Ok(
      sqlx::query_scalar(
        "INSERT INTO user_encrypted_data
         (user_id, data_label, encrypted_data, encryption_nonce, encryption_salt)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
      )
      .bind(user_id)
      .bind(data_label)
      .bind(encrypted_data)
      .bind(encryption_nonce)
      .bind(encryption_salt)
      .fetch_one(self)
      .await?,
    )
  }

  async fn update_encrypted_data(
    &self,
    id: i64,
    user_id: i64,
    encrypted_data: &str,
    encryption_nonce: &str,
    encryption_salt: &str,
  ) -> DatabaseResult<u64> {
    Ok(
      sqlx::query(
        "UPDATE user_encrypted_data
         SET encrypted_data = $1, encryption_nonce = $2, encryption_salt = $3
         WHERE id = $4 AND user_id = $5",
      )
      .bind(encrypted_data)
      .bind(encryption_nonce)
      .bind(encryption_salt)
      .bind(id)
      .bind(user_id)
      .execute(self)
      .await?
      .rows_affected(),
    )
  }

  async fn delete_encrypted_data(&self, user_id: i64, data_label: &str) -> DatabaseResult<u64> {
    Ok(
      sqlx::query("DELETE FROM user_encrypted_data WHERE user_id = $1 AND data_label = $2")
        .bind(user_id)
        .bind(data_label)
        .execute(self)
        .await?
        .rows_affected(),
    )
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

  async fn get_encrypted_data_row_by_id(
    &self,
    id: i64,
  ) -> DatabaseResult<Option<EncryptedDataRow>> {
    Ok(
      sqlx::query_as(
        "SELECT id, user_id, data_label, encrypted_data, encryption_nonce, encryption_salt, created_at
         FROM user_encrypted_data WHERE id = $1",
      )
      .bind(id)
      .fetch_optional(self)
      .await?,
    )
  }

  async fn get_encrypted_data_by_user_and_label(
    &self,
    user_id: i64,
    data_label: &str,
  ) -> DatabaseResult<Option<EncryptedDataRow>> {
    Ok(
      sqlx::query_as(
        "SELECT id, user_id, data_label, encrypted_data, encryption_nonce, encryption_salt, created_at
         FROM user_encrypted_data WHERE user_id = $1 AND data_label = $2",
      )
      .bind(user_id)
      .bind(data_label)
      .fetch_optional(self)
      .await?,
    )
  }

  async fn insert_encrypted_data(
    &self,
    user_id: i64,
    data_label: &str,
    encrypted_data: &str,
    encryption_nonce: &str,
    encryption_salt: &str,
  ) -> DatabaseResult<i64> {
    Ok(
      sqlx::query_scalar(
        "INSERT INTO user_encrypted_data
         (user_id, data_label, encrypted_data, encryption_nonce, encryption_salt)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
      )
      .bind(user_id)
      .bind(data_label)
      .bind(encrypted_data)
      .bind(encryption_nonce)
      .bind(encryption_salt)
      .fetch_one(self)
      .await?,
    )
  }

  async fn update_encrypted_data(
    &self,
    id: i64,
    user_id: i64,
    encrypted_data: &str,
    encryption_nonce: &str,
    encryption_salt: &str,
  ) -> DatabaseResult<u64> {
    Ok(
      sqlx::query(
        "UPDATE user_encrypted_data
         SET encrypted_data = $1, encryption_nonce = $2, encryption_salt = $3
         WHERE id = $4 AND user_id = $5",
      )
      .bind(encrypted_data)
      .bind(encryption_nonce)
      .bind(encryption_salt)
      .bind(id)
      .bind(user_id)
      .execute(self)
      .await?
      .rows_affected(),
    )
  }

  async fn delete_encrypted_data(&self, user_id: i64, data_label: &str) -> DatabaseResult<u64> {
    Ok(
      sqlx::query("DELETE FROM user_encrypted_data WHERE user_id = $1 AND data_label = $2")
        .bind(user_id)
        .bind(data_label)
        .execute(self)
        .await?
        .rows_affected(),
    )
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

  async fn get_encrypted_data_row_by_id(
    &self,
    id: i64,
  ) -> DatabaseResult<Option<EncryptedDataRow>> {
    match self {
      Self::Postgres(pool) => pool.get_encrypted_data_row_by_id(id).await,
      Self::SQLite(pool) => pool.get_encrypted_data_row_by_id(id).await,
    }
  }

  async fn get_encrypted_data_by_user_and_label(
    &self,
    user_id: i64,
    data_label: &str,
  ) -> DatabaseResult<Option<EncryptedDataRow>> {
    match self {
      Self::Postgres(pool) => {
        pool
          .get_encrypted_data_by_user_and_label(user_id, data_label)
          .await
      }
      Self::SQLite(pool) => {
        pool
          .get_encrypted_data_by_user_and_label(user_id, data_label)
          .await
      }
    }
  }

  async fn insert_encrypted_data(
    &self,
    user_id: i64,
    data_label: &str,
    encrypted_data: &str,
    encryption_nonce: &str,
    encryption_salt: &str,
  ) -> DatabaseResult<i64> {
    match self {
      Self::Postgres(pool) => {
        pool
          .insert_encrypted_data(
            user_id,
            data_label,
            encrypted_data,
            encryption_nonce,
            encryption_salt,
          )
          .await
      }
      Self::SQLite(pool) => {
        pool
          .insert_encrypted_data(
            user_id,
            data_label,
            encrypted_data,
            encryption_nonce,
            encryption_salt,
          )
          .await
      }
    }
  }

  async fn update_encrypted_data(
    &self,
    id: i64,
    user_id: i64,
    encrypted_data: &str,
    encryption_nonce: &str,
    encryption_salt: &str,
  ) -> DatabaseResult<u64> {
    match self {
      Self::Postgres(pool) => {
        pool
          .update_encrypted_data(
            id,
            user_id,
            encrypted_data,
            encryption_nonce,
            encryption_salt,
          )
          .await
      }
      Self::SQLite(pool) => {
        pool
          .update_encrypted_data(
            id,
            user_id,
            encrypted_data,
            encryption_nonce,
            encryption_salt,
          )
          .await
      }
    }
  }

  async fn delete_encrypted_data(&self, user_id: i64, data_label: &str) -> DatabaseResult<u64> {
    match self {
      Self::Postgres(pool) => pool.delete_encrypted_data(user_id, data_label).await,
      Self::SQLite(pool) => pool.delete_encrypted_data(user_id, data_label).await,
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
