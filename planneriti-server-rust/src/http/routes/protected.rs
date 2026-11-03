use axum::{Router, routing::get};

use crate::http::{AppState, routes::handlers::health};

pub fn router() -> Router<AppState> {
  Router::new().route("/health", get(health))
}
