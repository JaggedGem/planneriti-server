use axum::Extension;

use crate::{domain::admin::session::AdminSession, error::AppResult};

pub async fn get_session(Extension(_session): Extension<AdminSession>) -> AppResult<()> {
  Err(crate::error::AppError::NotImplemented(""))
}

pub async fn logout(Extension(_session): Extension<AdminSession>) -> AppResult<()> {
  Err(crate::error::AppError::NotImplemented(""))
}

pub async fn login() -> AppResult<()> {
  Err(crate::error::AppError::NotImplemented(""))
}
