use axum::{Router, routing::get};

use crate::http::AppState;

use super::handlers::{favicon, root};

pub fn router() -> Router<AppState> {
  Router::new()
    .route("/", get(root))
    .route("/favicon.ico", get(favicon))
}
