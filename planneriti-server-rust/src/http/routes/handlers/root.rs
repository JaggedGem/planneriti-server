use axum::{Json, http::StatusCode};
use serde::Serialize;

use crate::error::AppResult;

#[derive(Serialize)]
pub struct MessageResponse {
  message: String,
}

pub async fn root() -> AppResult<Json<MessageResponse>> {
  let body = Json(MessageResponse {
    message: String::from("PlannerITI API v3.0.0"),
  });

  Ok((StatusCode::OK, body))
}
