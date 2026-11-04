use axum::{
  Router,
  routing::{get, head},
};

use super::handlers::{favicon, keepalive, root, schedule};

pub fn router<S>() -> Router<S>
where
  S: Clone + Send + Sync + 'static,
{
  Router::new()
    .route("/", get(root))
    .route("/favicon.ico", get(favicon))
    .route("/api/schedule", get(schedule))
    .route("/api/keepalive", head(keepalive))
}
