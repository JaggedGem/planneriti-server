use axum::http::StatusCode;

use crate::error::{AppError, AppResult, NotFoundKind};

pub async fn favicon() -> StatusCode {
  StatusCode::NO_CONTENT
}

pub async fn not_found() -> AppResult<()> {
  Err(AppError::not_found(NotFoundKind::Route, None))
}
