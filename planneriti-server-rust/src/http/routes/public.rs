use axum::{
  Router,
  routing::{get, head},
};

use crate::http::routes::schedule;

use super::handlers::{favicon, keepalive, root};

pub fn router<S>() -> Router<S>
where
  S: Clone + Send + Sync + 'static,
{
  Router::new()
    .route("/", get(root))
    .route("/favicon.ico", get(favicon))
    .route("/api/keepalive", head(keepalive))
    .nest("/api/schedule", schedule::router())
}
