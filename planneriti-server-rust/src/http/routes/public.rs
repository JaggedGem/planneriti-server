use std::net::IpAddr;

use axum::{
  Router,
  routing::{get, head},
};
use axum_governor::GovernorLayer;

use crate::http::{AppState, routes::schedule};

use super::handlers::{favicon, keepalive, root};

pub fn router(general: GovernorLayer<IpAddr>) -> Router<AppState> {
  Router::new()
    .route("/", get(root))
    .route("/favicon.ico", get(favicon))
    .route("/api/keepalive", head(keepalive))
    .nest("/api/schedule", schedule::router())
    .layer(general)
}
