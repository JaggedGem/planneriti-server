use axum::Json;
use reqwest::StatusCode;

use crate::error::{AppResponse, AppResult};

pub async fn list() -> AppResult<Json<()>> {
  Ok(AppResponse::empty(StatusCode::NOT_IMPLEMENTED))
}
