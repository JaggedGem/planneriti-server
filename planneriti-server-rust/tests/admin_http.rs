mod common;

use axum::{
  body::{Body, to_bytes},
  extract::ConnectInfo,
  http::{HeaderValue, Request, StatusCode},
  response::Response,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc};
use planneriti_server_rust::{
  http::{build_router, dto::schedule::ByDateResponse},
  services::schedule::cache::ScheduleCache,
};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use tower::ServiceExt;

const FRONTEND_ORIGIN: &str = "https://app.example.com";
const ADMIN_PASSWORD: &str = "correct horse battery staple";
const SESSION_COOKIE: &str = "__Host-admin_session";

fn request(method: &str, path: &str) -> axum::http::request::Builder {
  Request::builder()
    .method(method)
    .uri(path)
    .header("host", "testserver")
    .extension(ConnectInfo(SocketAddr::new(
      IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
      3000,
    )))
}

async fn json_body(response: Response) -> Value {
  serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap()
}

fn set_cookie_values(response: &Response) -> Vec<String> {
  response
    .headers()
    .get_all("set-cookie")
    .iter()
    .map(|value| value.to_str().unwrap().to_owned())
    .collect()
}

fn session_cookie_from(response: &Response) -> String {
  let cookies = set_cookie_values(response);
  let cookie = cookies
    .iter()
    .find(|cookie| cookie.starts_with(SESSION_COOKIE))
    .unwrap_or_else(|| panic!("no {SESSION_COOKIE} cookie in {cookies:?}"));
  cookie.split(';').next().unwrap().trim().to_owned()
}

async fn login(
  router: &axum::Router,
  username: &str,
  password: &str,
  origin: Option<&str>,
) -> Response {
  let mut builder = request("POST", "/admin/login").header("content-type", "application/json");
  if let Some(origin) = origin {
    builder = builder.header("origin", origin);
  }
  router
    .clone()
    .oneshot(
      builder
        .body(Body::from(
          json!({"username": username, "password": password}).to_string(),
        ))
        .unwrap(),
    )
    .await
    .unwrap()
}

async fn patch_date_override(
  router: &axum::Router,
  id: i64,
  cookie: &str,
  body: Value,
) -> Response {
  router
    .clone()
    .oneshot(
      request("PATCH", &format!("/admin/schedule/overrides/{id}"))
        .header("origin", FRONTEND_ORIGIN)
        .header("cookie", cookie)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap(),
    )
    .await
    .unwrap()
}

async fn date_override_audit(pool: &sqlx::PgPool, id: i64) -> (Option<String>, DateTime<Utc>) {
  sqlx::query_as("SELECT updated_by, updated_at FROM date_overrides WHERE id = $1")
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn date_override_patch_records_audit_and_invalidates_cache_only_on_change() {
  let cache = ScheduleCache::new();
  let (state, _pg) = common::admin_state_with_cache(|_| {}, ADMIN_PASSWORD, cache.clone()).await;
  let pool = &state.database.0;
  let date = NaiveDate::from_ymd_opt(2026, 3, 18).unwrap();
  let previous_edit = Utc.with_ymd_and_hms(2020, 1, 1, 0, 0, 0).unwrap();
  let id: i64 = sqlx::query_scalar(
    "INSERT INTO date_overrides (date, mode, reason, source, is_active, updated_by, updated_at)
     VALUES ($1, 'modify', 'Original reason', 'manual', TRUE, 'previous-editor', $2)
     RETURNING id",
  )
  .bind(date)
  .bind(previous_edit)
  .fetch_one(pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO date_override_periods (override_id, period_index, start_time, end_time)
     VALUES ($1, 1, '09:00', '10:00')",
  )
  .bind(id)
  .execute(pool)
  .await
  .unwrap();
  cache
    .insert_base(
      date,
      ByDateResponse {
        date,
        weekday: date.weekday(),
        periods: Vec::new(),
        override_: None,
      },
    )
    .await
    .unwrap();

  let router = build_router(state.clone());
  let response = login(&router, "admin", ADMIN_PASSWORD, Some(FRONTEND_ORIGIN)).await;
  assert_eq!(response.status(), StatusCode::OK);
  let cookie = session_cookie_from(&response);
  let original_audit = (Some("previous-editor".to_owned()), previous_edit);

  let response = patch_date_override(&router, id, &cookie, json!({})).await;
  assert_eq!(response.status(), StatusCode::BAD_REQUEST);
  assert_eq!(json_body(response).await["code"], "EMPTY_UPDATE");
  assert_eq!(date_override_audit(pool, id).await, original_audit);
  assert!(cache.get_base(date).await.is_some());

  let response =
    patch_date_override(&router, id, &cookie, json!({"reason": "Original reason"})).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(json_body(response).await["reason"], "Original reason");
  assert_eq!(date_override_audit(pool, id).await, original_audit);
  assert!(cache.get_base(date).await.is_some());

  let response = patch_date_override(&router, id, &cookie, json!({"periods": []})).await;
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(json_body(response).await["periods"], json!([]));
  let (updated_by, updated_at) = date_override_audit(pool, id).await;
  assert_eq!(updated_by.as_deref(), Some("admin"));
  assert!(updated_at > previous_edit);
  assert!(cache.get_base(date).await.is_none());

  state.database.close().await;
}

#[tokio::test]
async fn date_override_bulk_delete_returns_missing_ids() {
  let (state, _pg) = common::admin_state(ADMIN_PASSWORD).await;
  let id: i64 = sqlx::query_scalar(
    "INSERT INTO date_overrides (date, mode, reason, source)
     VALUES ('2026-03-18', 'modify', 'Test override', 'manual')
     RETURNING id",
  )
  .fetch_one(&state.database.0)
  .await
  .unwrap();
  let router = build_router(state.clone());
  let response = login(&router, "admin", ADMIN_PASSWORD, Some(FRONTEND_ORIGIN)).await;
  assert_eq!(response.status(), StatusCode::OK);
  let cookie = session_cookie_from(&response);

  let response = router
    .oneshot(
      request("POST", "/admin/schedule/overrides/bulk-delete")
        .header("origin", FRONTEND_ORIGIN)
        .header("cookie", cookie)
        .header("content-type", "application/json")
        .body(Body::from(json!({"ids": [id, i64::MAX]}).to_string()))
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(
    json_body(response).await,
    json!({"requested": 2, "affected": 1, "not_found_ids": [i64::MAX]})
  );

  state.database.close().await;
}

#[tokio::test]
async fn date_override_bulk_status_reports_changed_unchanged_and_missing_ids() {
  let (state, _pg) = common::admin_state(ADMIN_PASSWORD).await;
  let pool = &state.database.0;
  let ids: Vec<i64> = sqlx::query_scalar(
    "INSERT INTO date_overrides (date, mode, reason, source, is_active)
     VALUES ('2026-03-18', 'modify', '', 'manual', TRUE),
            ('2026-03-19', 'modify', '', 'manual', TRUE)
     RETURNING id",
  )
  .fetch_all(pool)
  .await
  .unwrap();
  let changed_id = ids[0];
  let unchanged_id = ids[1];
  let missing_id = i64::MAX;
  let other_missing_id = missing_id - 1;
  let router = build_router(state.clone());
  let response = login(&router, "admin", ADMIN_PASSWORD, Some(FRONTEND_ORIGIN)).await;
  assert_eq!(response.status(), StatusCode::OK);
  let cookie = session_cookie_from(&response);

  let body = json!({"overrides": [
    {"id": changed_id, "status": true},
    {"id": missing_id, "status": false},
    {"id": unchanged_id, "status": true},
    {"id": changed_id, "status": false},
    {"id": other_missing_id, "status": true},
    {"id": missing_id, "status": true}
  ]});
  let response = router
    .oneshot(
      request("POST", "/admin/schedule/overrides/bulk-status")
        .header("origin", FRONTEND_ORIGIN)
        .header("cookie", cookie)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(
    json_body(response).await,
    json!({"requested": 4, "affected": 1, "unchanged": 1,
           "not_found_ids": [missing_id, other_missing_id]})
  );

  let active: bool = sqlx::query_scalar("SELECT is_active FROM date_overrides WHERE id = $1")
    .bind(changed_id)
    .fetch_one(pool)
    .await
    .unwrap();
  assert!(!active);

  state.database.close().await;
}

#[tokio::test]
async fn login_without_an_origin_is_rejected() {
  let (state, _pg) = common::admin_state(ADMIN_PASSWORD).await;
  let router = build_router(state.clone());

  let response = login(&router, "admin", ADMIN_PASSWORD, None).await;

  assert_eq!(response.status(), StatusCode::FORBIDDEN);
  assert!(set_cookie_values(&response).is_empty());
  let body = json_body(response).await;
  assert_eq!(body["code"], "INVALID_ORIGIN");
  assert_eq!(body["detail"], "Cross-origin request blocked");
  state.database.close().await;
}

#[tokio::test]
async fn login_rejects_origins_that_do_not_exactly_match() {
  let (state, _pg) = common::admin_state(ADMIN_PASSWORD).await;
  let router = build_router(state.clone());

  for origin in [
    "https://evil.example",
    // Same host, wrong scheme.
    "http://app.example.com",
    // Trusted origin with a path or trailing slash is not an exact match.
    "https://app.example.com/",
    "https://app.example.com/admin",
    // Subdomain or sibling of the trusted origin.
    "https://evil.app.example.com",
    "https://app.example.com.evil.example",
  ] {
    let response = login(&router, "admin", ADMIN_PASSWORD, Some(origin)).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN, "{origin}");
    assert!(set_cookie_values(&response).is_empty(), "{origin}");
  }

  // A duplicated Origin header is a smuggling attempt.
  let mut req = request("POST", "/admin/login")
    .header("content-type", "application/json")
    .header("origin", FRONTEND_ORIGIN)
    .body(Body::from(
      json!({"username": "admin", "password": ADMIN_PASSWORD}).to_string(),
    ))
    .unwrap();
  req
    .headers_mut()
    .append("origin", HeaderValue::from_static(FRONTEND_ORIGIN));
  assert_eq!(
    router.oneshot(req).await.unwrap().status(),
    StatusCode::FORBIDDEN
  );
  state.database.close().await;
}

#[tokio::test]
async fn login_with_the_trusted_origin_succeeds_and_sets_one_session_cookie() {
  let (state, _pg) = common::admin_state(ADMIN_PASSWORD).await;
  let router = build_router(state.clone());

  let response = login(&router, "admin", ADMIN_PASSWORD, Some(FRONTEND_ORIGIN)).await;

  assert_eq!(response.status(), StatusCode::OK);
  // CORS reflects only the trusted origin, with credentials enabled.
  assert_eq!(
    response.headers()["access-control-allow-origin"],
    FRONTEND_ORIGIN
  );
  assert_eq!(
    response.headers()["access-control-allow-credentials"],
    "true"
  );

  let cookies = set_cookie_values(&response);
  assert_eq!(
    cookies.len(),
    1,
    "duplicate set-cookie headers: {cookies:?}"
  );
  let cookie = cookies[0].clone();
  assert!(cookie.starts_with("__Host-admin_session="));
  assert!(cookie.contains("HttpOnly"));
  assert!(cookie.contains("Secure"));
  assert!(cookie.contains("SameSite=Lax"));
  assert!(cookie.contains("Path=/"));

  let body = json_body(response).await;
  assert_eq!(body["username"], "admin");
  assert_eq!(body["authenticated"], true);
  state.database.close().await;
}

#[tokio::test]
async fn login_trims_the_username() {
  let (state, _pg) = common::admin_state(ADMIN_PASSWORD).await;
  let router = build_router(state.clone());

  let response = login(&router, "  admin  ", ADMIN_PASSWORD, Some(FRONTEND_ORIGIN)).await;
  assert_eq!(response.status(), StatusCode::OK);
  let body = json_body(response).await;
  assert_eq!(body["username"], "admin");
  state.database.close().await;
}

#[tokio::test]
async fn login_without_a_configured_frontend_origin_falls_back_to_same_origin() {
  let (state, _pg) = common::admin_state_with(
    |config| {
      config.http.frontend_origin = None;
    },
    ADMIN_PASSWORD,
  )
  .await;
  let router = build_router(state.clone());

  // Same-origin (as a browser would send it) is accepted in development.
  let response = login(&router, "admin", ADMIN_PASSWORD, Some("http://testserver")).await;
  assert_eq!(response.status(), StatusCode::OK);

  // Cross-origin and https-origin requests are still rejected.
  for origin in [
    "http://evil.example",
    "https://testserver",
    "http://testserver:3001",
  ] {
    let response = login(&router, "admin", ADMIN_PASSWORD, Some(origin)).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN, "{origin}");
  }
  // No origin at all is still rejected.
  let response = login(&router, "admin", ADMIN_PASSWORD, None).await;
  assert_eq!(response.status(), StatusCode::FORBIDDEN);
  state.database.close().await;
}

#[tokio::test]
async fn login_rejects_invalid_and_blank_credentials() {
  let (state, _pg) = common::admin_state(ADMIN_PASSWORD).await;
  let router = build_router(state.clone());

  let response = login(&router, "admin", "wrong password", Some(FRONTEND_ORIGIN)).await;
  assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
  let body = json_body(response).await;
  assert_eq!(body["code"], "INVALID_CREDENTIALS");

  for (username, password) in [("   ", ADMIN_PASSWORD), ("admin", "")] {
    let response = login(&router, username, password, Some(FRONTEND_ORIGIN)).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{username:?}");
  }
  state.database.close().await;
}

#[tokio::test]
async fn session_requires_a_valid_session_cookie() {
  let (state, _pg) = common::admin_state(ADMIN_PASSWORD).await;
  let router = build_router(state.clone());

  let response = router
    .clone()
    .oneshot(
      request("GET", "/admin/session")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
  let body = json_body(response).await;
  assert_eq!(body["code"], "UNAUTHORIZED");

  let response = router
    .oneshot(
      request("GET", "/admin/session")
        .header("cookie", format!("{SESSION_COOKIE}=forged-token"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
  state.database.close().await;
}

#[tokio::test]
async fn session_returns_the_expiration_derived_from_the_max_lifetime() {
  let (state, _pg) = common::admin_state(ADMIN_PASSWORD).await;
  let router = build_router(state.clone());

  let login_response = login(&router, "admin", ADMIN_PASSWORD, Some(FRONTEND_ORIGIN)).await;
  let cookie = session_cookie_from(&login_response);

  let response = router
    .oneshot(
      request("GET", "/admin/session")
        .header("cookie", &cookie)
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  let body = json_body(response).await;
  assert_eq!(body["username"], "admin");
  assert_eq!(body["authenticated"], true);
  let expires_at: chrono::DateTime<Utc> = body["expires_at"].as_str().unwrap().parse().unwrap();
  let expected = Utc::now() + Duration::hours(8);
  assert!(
    (expires_at - expected).abs() < Duration::seconds(5),
    "expires_at {expires_at} is not now + max_lifetime {expected}"
  );
  state.database.close().await;
}

#[tokio::test]
async fn logout_revokes_the_session_and_clears_the_cookie() {
  let (state, _pg) = common::admin_state(ADMIN_PASSWORD).await;
  let router = build_router(state.clone());

  let login_response = login(&router, "admin", ADMIN_PASSWORD, Some(FRONTEND_ORIGIN)).await;
  let cookie = session_cookie_from(&login_response);

  let logout = router
    .clone()
    .oneshot(
      request("POST", "/admin/logout")
        .header("origin", FRONTEND_ORIGIN)
        .header("cookie", &cookie)
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(logout.status(), StatusCode::NO_CONTENT);

  let cookies = set_cookie_values(&logout);
  assert_eq!(cookies.len(), 1);
  assert!(
    cookies[0].starts_with(&format!("{SESSION_COOKIE}=;")),
    "cookie should be cleared: {:?}",
    cookies[0]
  );
  assert!(cookies[0].contains("Max-Age=0") || cookies[0].contains("Expires"));

  // The revoked session can no longer be used.
  let response = router
    .oneshot(
      request("GET", "/admin/session")
        .header("cookie", &cookie)
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
  state.database.close().await;
}

#[tokio::test]
async fn logout_requires_authentication_and_a_trusted_origin() {
  let (state, _pg) = common::admin_state(ADMIN_PASSWORD).await;
  let router = build_router(state.clone());

  // The trusted-origin policy runs before authentication.
  let response = router
    .clone()
    .oneshot(
      request("POST", "/admin/logout")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::FORBIDDEN);

  let login_response = login(&router, "admin", ADMIN_PASSWORD, Some(FRONTEND_ORIGIN)).await;
  let cookie = session_cookie_from(&login_response);

  let response = router
    .oneshot(
      request("POST", "/admin/logout")
        .header("cookie", &cookie)
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::FORBIDDEN);
  state.database.close().await;
}

#[tokio::test]
async fn state_changing_operations_cannot_be_sent_via_get() {
  let (state, _pg) = common::admin_state(ADMIN_PASSWORD).await;
  let router = build_router(state.clone());

  for (path, origin) in [
    ("/admin/login", Some(FRONTEND_ORIGIN)),
    ("/admin/logout", None),
  ] {
    let mut builder = request("GET", path);
    if let Some(origin) = origin {
      builder = builder.header("origin", origin);
    }
    let response = router
      .clone()
      .oneshot(builder.body(Body::empty()).unwrap())
      .await
      .unwrap();
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED, "{path}");
    assert_eq!(json_body(response).await["code"], "METHOD_NOT_ALLOWED");
  }

  // A GET to the logout route must not revoke an authenticated session.
  let login_response = login(&router, "admin", ADMIN_PASSWORD, Some(FRONTEND_ORIGIN)).await;
  let cookie = session_cookie_from(&login_response);
  let response = router
    .clone()
    .oneshot(
      request("GET", "/admin/logout")
        .header("origin", FRONTEND_ORIGIN)
        .header("cookie", &cookie)
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
  let response = router
    .oneshot(
      request("GET", "/admin/session")
        .header("cookie", &cookie)
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  state.database.close().await;
}

#[tokio::test]
async fn cors_preflight_for_admin_login_allows_only_the_trusted_origin() {
  let (state, _pg) = common::admin_state(ADMIN_PASSWORD).await;
  let router = build_router(state.clone());

  let preflight = router
    .clone()
    .oneshot(
      request("OPTIONS", "/admin/login")
        .header("origin", FRONTEND_ORIGIN)
        .header("access-control-request-method", "POST")
        .header("access-control-request-headers", "content-type")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(preflight.status(), StatusCode::OK);
  assert_eq!(
    preflight.headers()["access-control-allow-origin"],
    FRONTEND_ORIGIN
  );
  assert_eq!(
    preflight.headers()["access-control-allow-credentials"],
    "true"
  );
  assert!(
    preflight
      .headers()
      .get("access-control-allow-methods")
      .and_then(|value| value.to_str().ok())
      .is_some_and(|methods| methods.split(',').any(|method| method.trim() == "POST"))
  );

  let blocked = router
    .oneshot(
      request("OPTIONS", "/admin/login")
        .header("origin", "https://evil.example")
        .header("access-control-request-method", "POST")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(blocked.status(), StatusCode::OK);
  assert!(
    !blocked
      .headers()
      .contains_key("access-control-allow-origin")
  );
  state.database.close().await;
}
