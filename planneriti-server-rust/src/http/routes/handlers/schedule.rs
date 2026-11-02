use axum::{Json, http::StatusCode};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ScheduleResponse {
  message: String,
}

pub async fn schedule() -> (StatusCode, Json<ScheduleResponse>) {
  (
    StatusCode::NOT_IMPLEMENTED,
    Json(ScheduleResponse {
      message: String::from("Schedule endpoint not implemented yet"),
    }),
  )
}
