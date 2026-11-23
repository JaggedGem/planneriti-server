use axum::{Json, extract::State, http::StatusCode};
use serde::Serialize;

use crate::{
  db::Database,
  error::{AppError, AppResponse, AppResult, NotFoundKind},
};

#[derive(Debug, Serialize)]
pub struct HealthResponse {
  message: String,
  database: bool,
}

pub async fn favicon() -> AppResult<()> {
  Ok(AppResponse::new(StatusCode::NO_CONTENT, ()))
}

pub async fn not_found() -> AppResult<()> {
  Err(AppError::not_found(NotFoundKind::Route, None))
}

pub async fn health(State(database): State<Database>) -> AppResult<Json<HealthResponse>> {
  let db_response = database.health_check().await;

  match db_response {
    Ok(()) => {
      let body = Json(HealthResponse {
        message: String::from("All services working correctly"),
        database: true,
      });

      Ok(AppResponse::new(StatusCode::OK, body))
    }
    Err(error) => Err(error.into()),
  }
}

pub async fn keepalive() -> AppResult<()> {
  Ok(AppResponse::new(StatusCode::OK, ()))
}
