mod handlers;

use std::sync::Arc;

use axum::{Router, body::Body, http::Request, routing::get};
use tower::ServiceBuilder;
use tower_http::{
  ServiceBuilderExt,
  request_id::MakeRequestUuid,
  trace::{DefaultOnResponse, TraceLayer},
};
use tracing::Level;

use crate::{
  config::Config,
  http::handlers::{favicon, not_found, root},
};

#[derive(Clone)]
pub struct AppState {
  pub config: Arc<Config>,
}

pub fn build_router(state: AppState) -> Router {
  let middleware = ServiceBuilder::new()
    .set_x_request_id(MakeRequestUuid)
    .layer(
      TraceLayer::new_for_http()
        .make_span_with(|request: &Request<Body>| {
          let request_id = request
            .headers()
            .get("x-request-id")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("unknown");

          tracing::info_span!(
            "http_request",
            method = %request.method(),
            uri = %request.uri(),
            request_id = %request_id,
          )
        })
        .on_response(DefaultOnResponse::new().level(Level::INFO)),
    )
    .propagate_x_request_id();

  Router::new()
    .route("/", get(root))
    .route("/favicon.ico", get(favicon))
    .fallback(not_found)
    .layer(middleware)
    .with_state(state)
}
