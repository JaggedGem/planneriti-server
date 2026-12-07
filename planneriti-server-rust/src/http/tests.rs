use std::{
  io::{self, Read, Write},
  sync::{Arc, Mutex},
  time::Duration,
};

use axum::{
  Json, Router,
  body::{Body, Bytes, to_bytes},
  http::{Request, StatusCode},
  routing::{get, post},
};
use pretty_assertions::assert_eq;
use serde_json::Value;
use tower::ServiceExt;

use super::{
  AppState,
  middleware::{apply_observability, apply_policy},
};

// Reuse the same isolated state as the black-box router tests.
#[path = "../../tests/common/mod.rs"]
mod common;

fn router(state: AppState) -> Router {
  let routes = Router::new()
    .route("/echo", post(|body: Bytes| async move { body }))
    .route(
      "/slow",
      get(|| async {
        tokio::time::sleep(Duration::from_secs(60)).await;
        "late"
      }),
    )
    .route(
      "/large",
      get(|| async { Json(serde_json::json!({"text": "a".repeat(4096)})) }),
    );
  apply_observability(apply_policy(routes, state.config.clone())).with_state(state)
}

fn request(method: &str, path: &str) -> axum::http::request::Builder {
  Request::builder()
    .method(method)
    .uri(path)
    .header("host", "testserver")
    .header("origin", "https://app.example.com")
}

#[tokio::test]
async fn declared_and_streamed_body_limits_return_json_with_cors_and_security_headers() {
  // Exercise a configured limit above Axum's default 2 MiB extractor limit.
  let limit = 3 * 1024 * 1024;
  let (state, _pg) = common::state_with(|config| config.http.max_body_bytes = limit).await;
  let router = router(state);
  let declared = request("POST", "/echo")
    .header("content-length", limit + 1)
    .body(Body::from(vec![b'x'; limit + 1]))
    .unwrap();
  let streamed = request("POST", "/echo")
    .body(Body::from_stream(futures_util::stream::iter([
      Ok::<_, io::Error>(Bytes::from(vec![b'x'; limit])),
      Ok(Bytes::from_static(b"y")),
    ])))
    .unwrap();
  for req in [declared, streamed] {
    let response = router.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(
      response.headers()["access-control-allow-origin"],
      "https://app.example.com"
    );
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert!(response.headers().contains_key("x-request-id"));
    let body: Value =
      serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(body["code"], "PAYLOAD_TOO_LARGE");
  }
  let response = router
    .oneshot(
      request("POST", "/echo")
        .body(Body::from(vec![b'x'; limit]))
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(
    to_bytes(response.into_body(), limit).await.unwrap().len(),
    limit
  );
}

#[tokio::test]
async fn stalled_body_reads_and_handlers_are_bounded() {
  let (state, _pg) = common::state().await;
  let router = router(state);
  let stalled = request("POST", "/echo")
    .body(Body::from_stream(futures_util::stream::pending::<
      Result<Bytes, io::Error>,
    >()))
    .unwrap();
  for req in [
    stalled,
    request("GET", "/slow").body(Body::empty()).unwrap(),
  ] {
    let response = tokio::time::timeout(Duration::from_secs(3), router.clone().oneshot(req))
      .await
      .unwrap()
      .unwrap();
    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    assert_eq!(
      response.headers()["access-control-allow-origin"],
      "https://app.example.com"
    );
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body: Value =
      serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(body["detail"], "Request timed out");
  }
}

#[tokio::test]
async fn gzip_negotiation_preserves_json_and_vary() {
  let (state, _pg) = common::state().await;
  let router = router(state);
  let response = router
    .clone()
    .oneshot(
      request("GET", "/large")
        .header("accept-encoding", "gzip")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.headers()["content-encoding"], "gzip");
  assert!(response.headers().get_all("vary").iter().any(|value| {
    value
      .to_str()
      .unwrap()
      .to_lowercase()
      .contains("accept-encoding")
  }));
  let compressed = to_bytes(response.into_body(), 8192).await.unwrap();
  let mut decoded = String::new();
  flate2::read::GzDecoder::new(compressed.as_ref())
    .read_to_string(&mut decoded)
    .unwrap();
  assert_eq!(
    serde_json::from_str::<Value>(&decoded).unwrap()["text"],
    "a".repeat(4096)
  );
  let response = router
    .oneshot(request("GET", "/large").body(Body::empty()).unwrap())
    .await
    .unwrap();
  assert!(!response.headers().contains_key("content-encoding"));
}

#[derive(Clone)]
struct LogWriter(Arc<Mutex<Vec<u8>>>);
impl Write for LogWriter {
  fn write(&mut self, data: &[u8]) -> io::Result<usize> {
    self.0.lock().unwrap().extend_from_slice(data);
    Ok(data.len())
  }
  fn flush(&mut self) -> io::Result<()> {
    Ok(())
  }
}

#[tokio::test]
async fn logs_contain_request_context_without_query_credentials() {
  let output = Arc::new(Mutex::new(Vec::new()));
  let writer = LogWriter(output.clone());
  let subscriber = tracing_subscriber::fmt()
    .with_ansi(false)
    .with_max_level(tracing::Level::INFO)
    .with_writer(move || writer.clone())
    .finish();
  // A global subscriber avoids thread-local callsite-interest races with other
  // tests exercising these same middleware spans concurrently.
  tracing::subscriber::set_global_default(subscriber).unwrap();
  let (state, _pg) = common::state().await;
  let response = router(state)
    .oneshot(
      request("GET", "/large?token=secret-reset-token")
        .header("api-key", "secret-api-key")
        .header("authorization", "Bearer secret-bearer")
        .header("x-request-id", "trace-test-42")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  to_bytes(response.into_body(), 8192).await.unwrap();
  let logs = String::from_utf8(output.lock().unwrap().clone()).unwrap();
  assert!(logs.contains("trace-test-42"), "{logs}");
  assert!(logs.contains("/large"));
  assert!(!logs.contains("secret-"), "{logs}");
}
