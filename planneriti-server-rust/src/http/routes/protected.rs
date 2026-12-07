use std::net::IpAddr;

use axum::{Router, routing::get};
use axum_governor::GovernorLayer;

use crate::http::{AppState, routes::handlers::health};

pub fn router(expensive: GovernorLayer<IpAddr>) -> Router<AppState> {
  Router::new().route("/health", get(health)).layer(expensive)
}
