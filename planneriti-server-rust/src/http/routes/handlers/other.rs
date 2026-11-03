use axum::{Json, extract::State, http::StatusCode};
use serde::Serialize;

use crate::{
  error::{AppError, AppResult, NotFoundKind},
  http::AppState,
};

#[derive(Debug, Serialize)]
pub struct HealthResponse {
  message: String,
  database: bool,
}

pub async fn favicon() -> StatusCode {
  StatusCode::NO_CONTENT
}

pub async fn not_found() -> AppResult<()> {
  Err(AppError::not_found(NotFoundKind::Route, None))
}

pub async fn health(
  State(state): State<AppState>,
) -> AppResult<(StatusCode, Json<HealthResponse>)> {
  let db_response = state.database.health_check().await;

  match db_response {
    Ok(()) => {
      let body = Json(HealthResponse {
        message: String::from("All services working correctly"),
        database: true,
      });

      Ok((StatusCode::OK, body))
    }
    Err(error) => Err(AppError::Internal {
      context: "The database is not working correctly",
      source: error.into(),
    }),
  }
}
