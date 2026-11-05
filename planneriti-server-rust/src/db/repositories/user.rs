use crate::db::{Database, DatabaseResult, models::user::UserRow};

pub trait UserRepository {
  async fn get_user_by_email(db: &Database, email: &str) -> DatabaseResult<Option<UserRow>>;

  async fn get_user_by_id(db: &Database, id: u64) -> DatabaseResult<Option<UserRow>>;

  async fn get_user_by_reset_token(
    db: &Database,
    reset_token: &str,
  ) -> DatabaseResult<Option<UserRow>>;

  async fn get_user_by_verification_token(
    db: &Database,
    verification_token: &str,
  ) -> DatabaseResult<Option<UserRow>>;
}
