use axum::{
  Router,
  routing::{get, head},
};

use crate::http::AppState;

use super::handlers::{favicon, keepalive, root, schedule};

pub fn router() -> Router<AppState> {
  Router::new()
    .route("/", get(root))
    .route("/favicon.ico", get(favicon))
    .route("/api/schedule", get(schedule))
    .route("/api/keepalive", head(keepalive))
}
