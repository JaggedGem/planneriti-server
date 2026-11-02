use axum::{Router, body::Body, http::Request};
use tower::ServiceBuilder;
use tower_http::{
  ServiceBuilderExt,
  request_id::MakeRequestUuid,
  trace::{DefaultOnResponse, TraceLayer},
};
use tracing::Level;

pub fn apply_observability<T>(router: Router<T>) -> Router<T>
where
  T: Clone + Send + Sync + 'static,
{
  let mw = ServiceBuilder::new()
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

  router.layer(mw)
}
