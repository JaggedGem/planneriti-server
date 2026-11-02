use axum::{Router, routing::get};

use crate::http::{AppState, routes::handlers::schedule};

pub fn router() -> Router<AppState> {
  Router::new().route("/api/schedule", get(schedule))
}
