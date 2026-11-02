use axum::{Json, http::StatusCode};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ScheduleResponse {
  message: String,
}

pub async fn login() -> (StatusCode, Json<ScheduleResponse>) {
  (
    StatusCode::NOT_IMPLEMENTED,
    Json(ScheduleResponse {
      message: String::from("Admin login endpoint not implemented yet"),
    }),
  )
}
