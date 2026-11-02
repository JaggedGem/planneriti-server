use axum::{Json, http::StatusCode};
use serde::Serialize;

use crate::error::{AppError, AppResult, NotFoundKind};

#[derive(Serialize)]
pub struct MessageResponse {
  message: String,
}

pub async fn root() -> (StatusCode, Json<MessageResponse>) {
  let body = Json(MessageResponse {
    message: String::from("PlannerITI API v3.0.0"),
  });

  (StatusCode::OK, body)
}

pub async fn favicon() -> StatusCode {
  StatusCode::NO_CONTENT
}

pub async fn not_found() -> AppResult<()> {
  Err(AppError::not_found(NotFoundKind::Route, None))
}
