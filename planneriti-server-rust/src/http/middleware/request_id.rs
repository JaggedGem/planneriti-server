use axum::{
  Router,
  extract::Request,
  http::HeaderValue,
  middleware::{Next, from_fn},
  response::Response,
};
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::Level;
use uuid::Uuid;

async fn request_id(mut request: Request, next: Next) -> Response {
  let provided = request
    .headers()
    .get("x-request-id")
    .filter(|value| {
      request.headers().get_all("x-request-id").iter().count() == 1
        && !value.is_empty()
        && value.len() <= 128
        && value
          .as_bytes()
          .iter()
          .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(byte))
    })
    .cloned();
  let id = provided.unwrap_or_else(|| {
    HeaderValue::from_str(&Uuid::new_v4().to_string()).expect("UUID is a valid header")
  });
  request.headers_mut().insert("x-request-id", id.clone());
  let mut response = next.run(request).await;
  response.headers_mut().insert("x-request-id", id);
  response
}

pub fn apply_observability<S>(router: Router<S>) -> Router<S>
where
  S: Clone + Send + Sync + 'static,
{
  router.layer(TraceLayer::new_for_http()
    .make_span_with(|request: &Request| {
      tracing::info_span!("http_request", method = %request.method(),
        // Verification/reset links carry credentials in the query string.
        path = %request.uri().path(),
        request_id = %request.headers().get("x-request-id").and_then(|value| value.to_str().ok()).unwrap_or("unknown"))
    })
    .on_response(DefaultOnResponse::new().level(Level::INFO)))
    .layer(from_fn(request_id))
}
