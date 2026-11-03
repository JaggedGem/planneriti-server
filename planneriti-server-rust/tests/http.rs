mod common;

use axum::{
  body::{Body, to_bytes},
  http::{HeaderValue, Request, StatusCode},
  response::Response,
};
use planneriti_server_rust::http::build_router;
use serde_json::{Value, json};
use tower::ServiceExt;

fn request(method: &str, path: &str) -> axum::http::request::Builder {
  Request::builder()
    .method(method)
    .uri(path)
    .header("host", "testserver")
}

async fn json_body(response: Response) -> Value {
  serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap()
}

fn assert_security(response: &Response) {
  assert_eq!(response.headers()["x-content-type-options"], "nosniff");
  assert_eq!(response.headers()["x-frame-options"], "DENY");
  assert_eq!(response.headers()["referrer-policy"], "same-origin");
  assert!(response.headers().contains_key("content-security-policy"));
  assert!(response.headers().contains_key("x-request-id"));
}

#[tokio::test]
async fn public_health_and_placeholder_contracts() {
  let router = build_router(common::state().await);
  let response = router
    .clone()
    .oneshot(request("GET", "/").body(Body::empty()).unwrap())
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  assert_security(&response);
  assert_eq!(response.headers()["cache-control"], "public, max-age=300");
  assert_eq!(
    json_body(response).await,
    json!({"message": "PlannerITI API v3.0.0"})
  );
  for path in ["/api/schedule", "/admin"] {
    let response = router
      .clone()
      .oneshot(request("GET", path).body(Body::empty()).unwrap())
      .await
      .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{path}");
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(json_body(response).await["code"], "NOT_IMPLEMENTED");
  }
  for path in ["/", "/api/keepalive"] {
    let response = router
      .clone()
      .oneshot(request("HEAD", path).body(Body::empty()).unwrap())
      .await
      .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
      to_bytes(response.into_body(), 1024)
        .await
        .unwrap()
        .is_empty()
    );
  }
  let favicon = router
    .clone()
    .oneshot(request("GET", "/favicon.ico").body(Body::empty()).unwrap())
    .await
    .unwrap();
  assert_eq!(favicon.status(), StatusCode::NO_CONTENT);
  assert!(
    to_bytes(favicon.into_body(), 1024)
      .await
      .unwrap()
      .is_empty()
  );
}

#[tokio::test]
async fn api_key_cannot_be_omitted_forged_or_duplicated() {
  let state = common::state().await;
  let key = state.config.security.api_key.clone();
  let router = build_router(state.clone());
  for value in [None, Some("wrong"), Some("")] {
    let mut req = request("GET", "/health");
    if let Some(value) = value {
      req = req.header("api-key", value);
    }
    let response = router
      .clone()
      .oneshot(req.body(Body::empty()).unwrap())
      .await
      .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_security(&response);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body = json_body(response).await;
    assert_eq!(body["detail"], "Invalid or missing API key");
    assert_eq!(body["code"], "UNAUTHORIZED");
  }
  let mut req = request("GET", "/health")
    .header("api-key", &key)
    .body(Body::empty())
    .unwrap();
  req
    .headers_mut()
    .append("api-key", HeaderValue::from_static("wrong"));
  assert_eq!(
    router.clone().oneshot(req).await.unwrap().status(),
    StatusCode::UNAUTHORIZED
  );
  let response = router
    .clone()
    .oneshot(
      request("GET", "/health")
        .header("api-key", &key)
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(response.headers()["cache-control"], "no-store");
  assert_eq!(json_body(response).await["database"], true);
  state.database.close().await;
  let response = router
    .oneshot(
      request("GET", "/health")
        .header("api-key", key)
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
  assert_eq!(json_body(response).await["code"], "DATABASE_UNAVAILABLE");
}

#[tokio::test]
async fn unknown_paths_and_methods_keep_http_semantics() {
  let router = build_router(common::state().await);
  for path in [
    "/missing",
    "/api/schedule/week-evil",
    "/admin/private",
    "/health/",
    "/api/schedule/",
  ] {
    let response = router
      .clone()
      .oneshot(request("GET", path).body(Body::empty()).unwrap())
      .await
      .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(json_body(response).await["detail"], "Not Found");
  }
  for (method, path, allow) in [("POST", "/", "GET,HEAD"), ("GET", "/api/keepalive", "HEAD")] {
    let response = router
      .clone()
      .oneshot(request(method, path).body(Body::empty()).unwrap())
      .await
      .unwrap();
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(response.headers()["allow"], allow);
    assert_eq!(json_body(response).await["detail"], "Method Not Allowed");
  }
}

#[tokio::test]
async fn host_policy_checks_ports_wildcard_boundaries_and_ambiguous_headers() {
  let router = build_router(common::state().await);
  for host in [
    "TESTSERVER:8080",
    "localhost",
    "[::1]:3000",
    "a.school.example",
    "a.b.school.example",
  ] {
    let response = router
      .clone()
      .oneshot(
        Request::builder()
          .uri("/")
          .header("host", host)
          .body(Body::empty())
          .unwrap(),
      )
      .await
      .unwrap();
    assert_eq!(response.status(), StatusCode::OK, "{host}");
  }
  for host in [
    None,
    Some("evil.example"),
    Some("school.example"),
    Some("evilschool.example"),
    Some("testserver.evil"),
    Some("user@testserver"),
    Some("testserver:invalid"),
    Some("testserver:65536"),
    Some("testserver,evil.example"),
  ] {
    let mut req = Request::builder().uri("/");
    if let Some(host) = host {
      req = req.header("host", host);
    }
    let response = router
      .clone()
      .oneshot(req.body(Body::empty()).unwrap())
      .await
      .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{host:?}");
    assert_security(&response);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(json_body(response).await["code"], "INVALID_HOST");
  }
  let mut req = request("GET", "/").body(Body::empty()).unwrap();
  req
    .headers_mut()
    .append("host", HeaderValue::from_static("evil.example"));
  assert_eq!(
    router.clone().oneshot(req).await.unwrap().status(),
    StatusCode::BAD_REQUEST
  );
  let req = request("GET", "http://evil.example/")
    .body(Body::empty())
    .unwrap();
  assert_eq!(
    router.oneshot(req).await.unwrap().status(),
    StatusCode::BAD_REQUEST
  );
}

#[tokio::test]
async fn cors_preflight_is_public_but_does_not_bypass_host_checks() {
  let router = build_router(common::state().await);
  for (origin, allowed) in [
    ("https://app.example.com", true),
    ("https://evil.example", false),
  ] {
    let response = router
      .clone()
      .oneshot(
        request("OPTIONS", "/health")
          .header("origin", origin)
          .header("access-control-request-method", "GET")
          .header("access-control-request-headers", "api-key,x-request-id")
          .body(Body::empty())
          .unwrap(),
      )
      .await
      .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
      response
        .headers()
        .contains_key("access-control-allow-origin"),
      allowed
    );
    assert_security(&response);
    assert_eq!(response.headers()["cache-control"], "no-store");
  }
  let req = Request::builder()
    .method("OPTIONS")
    .uri("/health")
    .header("host", "evil.example")
    .header("origin", "https://app.example.com")
    .header("access-control-request-method", "GET")
    .body(Body::empty())
    .unwrap();
  assert_eq!(
    router.clone().oneshot(req).await.unwrap().status(),
    StatusCode::BAD_REQUEST
  );
  let response = router
    .oneshot(
      request("GET", "/health")
        .header("origin", "https://app.example.com")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
  assert_eq!(
    response.headers()["access-control-allow-origin"],
    "https://app.example.com"
  );
}

#[tokio::test]
async fn request_ids_are_bounded_and_forwarded_proto_is_not_trusted() {
  let router = build_router(common::state().await);
  let response = router
    .clone()
    .oneshot(
      request("GET", "/missing")
        .header("x-request-id", "client-123_abc.0")
        .header("x-forwarded-proto", "https")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.headers()["x-request-id"], "client-123_abc.0");
  assert!(!response.headers().contains_key("strict-transport-security"));
  for id in ["".to_owned(), "a".repeat(129), "invalid id".to_owned()] {
    let response = router
      .clone()
      .oneshot(
        request("GET", "/")
          .header("x-request-id", &id)
          .body(Body::empty())
          .unwrap(),
      )
      .await
      .unwrap();
    assert!(uuid::Uuid::parse_str(response.headers()["x-request-id"].to_str().unwrap()).is_ok());
  }
  let mut state = common::state().await;
  std::sync::Arc::make_mut(&mut state.config).production = true;
  let response = build_router(state)
    .oneshot(request("GET", "/").body(Body::empty()).unwrap())
    .await
    .unwrap();
  assert_eq!(
    response.headers()["strict-transport-security"],
    "max-age=31536000; includeSubDomains"
  );
}
