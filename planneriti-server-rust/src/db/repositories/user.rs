use chrono::NaiveDateTime;
use sqlx::{Pool, Postgres, Sqlite};

use crate::db::{Database, DatabaseResult, models::user::UserRow};

// todo: return the domain struct
pub trait UserRepository {
  fn get_user_by_email(
    &self,
    email: &str,
  ) -> impl Future<Output = DatabaseResult<Option<UserRow>>> + Send;

  fn get_user_by_id(&self, id: i64)
  -> impl Future<Output = DatabaseResult<Option<UserRow>>> + Send;

  fn get_user_by_reset_token(
    &self,
    reset_token: &str,
  ) -> impl Future<Output = DatabaseResult<Option<UserRow>>> + Send;

  fn get_user_by_verification_token(
    &self,
    verification_token: &str,
  ) -> impl Future<Output = DatabaseResult<Option<UserRow>>> + Send;

  fn update_last_login(&self, id: i64) -> impl Future<Output = DatabaseResult<u64>> + Send;

  fn set_verification_token(
    &self,
    id: i64,
    token: Option<&str>,
  ) -> impl Future<Output = DatabaseResult<u64>> + Send;

  fn set_reset_token(
    &self,
    id: i64,
    token: Option<&str>,
    expires_at: Option<NaiveDateTime>,
  ) -> impl Future<Output = DatabaseResult<u64>> + Send;

  fn delete_user(&self, id: i64) -> impl Future<Output = DatabaseResult<u64>> + Send;
}

macro_rules! impl_user_repository {
  ($database:ty) => {
    impl UserRepository for Pool<$database> {
      async fn get_user_by_email(&self, email: &str) -> DatabaseResult<Option<UserRow>> {
        Ok(
          sqlx::query_as(
            r#"
            SELECT id, email, password_hash, encryption_salt, encryption_nonce,
                   is_active, is_verified, verification_token, reset_token,
                   reset_token_expires, created_at, last_login
            FROM users
            WHERE email = $1
            "#,
          )
          .bind(email)
          .fetch_optional(self)
          .await?,
        )
      }

      async fn get_user_by_id(&self, id: i64) -> DatabaseResult<Option<UserRow>> {
        Ok(
          sqlx::query_as(
            r#"
            SELECT id, email, password_hash, encryption_salt, encryption_nonce,
                   is_active, is_verified, verification_token, reset_token,
                   reset_token_expires, created_at, last_login
            FROM users
            WHERE id = $1
            "#,
          )
          .bind(id)
          .fetch_optional(self)
          .await?,
        )
      }

      async fn get_user_by_reset_token(
        &self,
        reset_token: &str,
      ) -> DatabaseResult<Option<UserRow>> {
        Ok(
          sqlx::query_as(
            r#"
            SELECT id, email, password_hash, encryption_salt, encryption_nonce,
                   is_active, is_verified, verification_token, reset_token,
                   reset_token_expires, created_at, last_login
            FROM users
            WHERE reset_token = $1
            "#,
          )
          .bind(reset_token)
          .fetch_optional(self)
          .await?,
        )
      }

      async fn get_user_by_verification_token(
        &self,
        verification_token: &str,
      ) -> DatabaseResult<Option<UserRow>> {
        Ok(
          sqlx::query_as(
            r#"
            SELECT id, email, password_hash, encryption_salt, encryption_nonce,
                   is_active, is_verified, verification_token, reset_token,
                   reset_token_expires, created_at, last_login
            FROM users
            WHERE verification_token = $1
            "#,
          )
          .bind(verification_token)
          .fetch_optional(self)
          .await?,
        )
      }

      async fn update_last_login(&self, id: i64) -> DatabaseResult<u64> {
        Ok(
          sqlx::query("UPDATE users SET last_login = CURRENT_TIMESTAMP WHERE id = $1")
            .bind(id)
            .execute(self)
            .await?
            .rows_affected(),
        )
      }

      async fn set_verification_token(&self, id: i64, token: Option<&str>) -> DatabaseResult<u64> {
        Ok(
          sqlx::query("UPDATE users SET verification_token = $1, is_verified = $2 WHERE id = $3")
            .bind(token)
            .bind(token.is_none())
            .bind(id)
            .execute(self)
            .await?
            .rows_affected(),
        )
      }

      async fn set_reset_token(
        &self,
        id: i64,
        token: Option<&str>,
        expires_at: Option<NaiveDateTime>,
      ) -> DatabaseResult<u64> {
        Ok(
          sqlx::query("UPDATE users SET reset_token = $1, reset_token_expires = $2 WHERE id = $3")
            .bind(token)
            .bind(expires_at)
            .bind(id)
            .execute(self)
            .await?
            .rows_affected(),
        )
      }

      async fn delete_user(&self, id: i64) -> DatabaseResult<u64> {
        Ok(
          sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(id)
            .execute(self)
            .await?
            .rows_affected(),
        )
      }
    }
  };
}

impl_user_repository!(Postgres);
impl_user_repository!(Sqlite);

impl UserRepository for Database {
  async fn get_user_by_email(&self, email: &str) -> DatabaseResult<Option<UserRow>> {
    match self {
      Self::Postgres(pool) => pool.get_user_by_email(email).await,
      Self::SQLite(pool) => pool.get_user_by_email(email).await,
    }
  }

  async fn get_user_by_id(&self, id: i64) -> DatabaseResult<Option<UserRow>> {
    match self {
      Self::Postgres(pool) => pool.get_user_by_id(id).await,
      Self::SQLite(pool) => pool.get_user_by_id(id).await,
    }
  }

  async fn get_user_by_reset_token(&self, reset_token: &str) -> DatabaseResult<Option<UserRow>> {
    match self {
      Self::Postgres(pool) => pool.get_user_by_reset_token(reset_token).await,
      Self::SQLite(pool) => pool.get_user_by_reset_token(reset_token).await,
    }
  }

  async fn get_user_by_verification_token(
    &self,
    verification_token: &str,
  ) -> DatabaseResult<Option<UserRow>> {
    match self {
      Self::Postgres(pool) => {
        pool
          .get_user_by_verification_token(verification_token)
          .await
      }
      Self::SQLite(pool) => {
        pool
          .get_user_by_verification_token(verification_token)
          .await
      }
    }
  }

  async fn update_last_login(&self, id: i64) -> DatabaseResult<u64> {
    match self {
      Self::Postgres(pool) => pool.update_last_login(id).await,
      Self::SQLite(pool) => pool.update_last_login(id).await,
    }
  }

  async fn set_verification_token(&self, id: i64, token: Option<&str>) -> DatabaseResult<u64> {
    match self {
      Self::Postgres(pool) => pool.set_verification_token(id, token).await,
      Self::SQLite(pool) => pool.set_verification_token(id, token).await,
    }
  }

  async fn set_reset_token(
    &self,
    id: i64,
    token: Option<&str>,
    expires_at: Option<NaiveDateTime>,
  ) -> DatabaseResult<u64> {
    match self {
      Self::Postgres(pool) => pool.set_reset_token(id, token, expires_at).await,
      Self::SQLite(pool) => pool.set_reset_token(id, token, expires_at).await,
    }
  }

  async fn delete_user(&self, id: i64) -> DatabaseResult<u64> {
    match self {
      Self::Postgres(pool) => pool.delete_user(id).await,
      Self::SQLite(pool) => pool.delete_user(id).await,
    }
  }
}
