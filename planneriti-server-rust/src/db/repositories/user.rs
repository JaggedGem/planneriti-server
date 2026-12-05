use chrono::NaiveDateTime;

use crate::db::{Database, DatabaseResult, models::user::UserRow};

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

impl UserRepository for Database {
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
      .fetch_optional(&self.0)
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
      .fetch_optional(&self.0)
      .await?,
    )
  }

  async fn get_user_by_reset_token(&self, reset_token: &str) -> DatabaseResult<Option<UserRow>> {
    Ok(
      sqlx::query_as(
        r#"
        SELECT id, email, password_hash, encryption_salt, encryption_nonce,
               is_active, is_verified, verification_token, reset_token,
               reset_token_expires, created_at, last_login
        FROM users
        WHERE reset_token = $1 AND is_active IS TRUE
          AND reset_token_expires > CURRENT_TIMESTAMP AT TIME ZONE 'UTC'
        "#,
      )
      .bind(reset_token)
      .fetch_optional(&self.0)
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
        WHERE verification_token = $1 AND is_active IS TRUE
        "#,
      )
      .bind(verification_token)
      .fetch_optional(&self.0)
      .await?,
    )
  }

  async fn update_last_login(&self, id: i64) -> DatabaseResult<u64> {
    Ok(
      sqlx::query("UPDATE users SET last_login = CURRENT_TIMESTAMP WHERE id = $1")
        .bind(id)
        .execute(&self.0)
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
        .execute(&self.0)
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
        .execute(&self.0)
        .await?
        .rows_affected(),
    )
  }

  async fn delete_user(&self, id: i64) -> DatabaseResult<u64> {
    Ok(
      sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(id)
        .execute(&self.0)
        .await?
        .rows_affected(),
    )
  }
}
