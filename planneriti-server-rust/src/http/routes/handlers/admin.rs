use crate::error::{AppError, AppResult};

pub async fn login() -> AppResult<()> {
  Err(AppError::NotImplemented(
    "Admin login endpoint not implemented yet",
  ))
}
