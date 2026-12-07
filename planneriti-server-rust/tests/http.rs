mod common;

use axum::{
  body::{Body, to_bytes},
  extract::ConnectInfo,
  http::{HeaderValue, Request, StatusCode},
  response::Response,
};
use chrono::{NaiveDate, Utc};
use planneriti_server_rust::http::build_router;
use planneriti_server_rust::{
  db::models::schedule::ScheduleSyncStateRow,
  db::repositories::default_schedule::ScheduleRepository, domain::schedule::period::SchedulePeriod,
};
use pretty_assertions::assert_eq;
use secrecy::ExposeSecret;
use serde_json::{Value, json};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use tower::ServiceExt;

const TESTSERVER_ADDR: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)), 3000);

fn request(method: &str, path: &str) -> axum::http::request::Builder {
  Request::builder()
    .method(method)
    .uri(path)
    .header("host", "testserver")
    .extension(ConnectInfo(TESTSERVER_ADDR))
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
  let (state, _pg) = common::state().await;
  let router = build_router(state);
  let response = router
    .clone()
    .oneshot(request("GET", "/").body(Body::empty()).unwrap())
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  assert_security(&response);
  assert_eq!(response.headers()["cache-control"], "public, max-age=86400");
  assert_eq!(
    json_body(response).await,
    json!({"message": "PlannerITI API v3.0.0"})
  );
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
  let (state, _pg) = common::state().await;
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
    .header("api-key", key.expose_secret())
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
        .header("api-key", key.expose_secret())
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
        .header("api-key", key.expose_secret())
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
  let (state, _pg) = common::state().await;
  let router = build_router(state);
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
  let (state, _pg) = common::state().await;
  let router = build_router(state);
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
          .extension(ConnectInfo(TESTSERVER_ADDR))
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
    let mut req = Request::builder()
      .uri("/")
      .extension(ConnectInfo(TESTSERVER_ADDR));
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
  let (state, _pg) = common::state().await;
  let router = build_router(state);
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
  let (state, _pg) = common::state().await;
  let router = build_router(state);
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
  let (mut state, _pg) = common::state().await;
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

#[tokio::test]
async fn schedule_date_and_week_endpoints_apply_database_overrides() {
  let (state, _pg) = common::state().await;
  let now = Utc::now();
  state
    .database
    .update_default_schedule(
      &ScheduleSyncStateRow {
        import_id: "test-schedule".into(),
        published_at: now,
        last_checked_at: now,
      },
      &[
        SchedulePeriod::new(
          0,
          chrono::NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
          chrono::NaiveTime::from_hms_opt(9, 20, 0).unwrap(),
        )
        .unwrap(),
        SchedulePeriod::new(
          1,
          chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap(),
          chrono::NaiveTime::from_hms_opt(10, 50, 0).unwrap(),
        )
        .unwrap(),
      ],
    )
    .await
    .unwrap();

  let pool = &state.database.0;
  let override_id: i64 = sqlx::query_scalar(
    "INSERT INTO date_overrides (date, mode, reason, source, is_active)
     VALUES ('2026-03-18', 'modify', 'Exam period', 'manual', TRUE)
     RETURNING id",
  )
  .fetch_one(pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO date_override_periods (override_id, period_index, start_time, end_time)
     VALUES ($1, 0, '08:15', '09:35')",
  )
  .bind(override_id)
  .execute(pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO date_override_removed_periods (override_id, period_index)
     VALUES ($1, 1)",
  )
  .bind(override_id)
  .execute(pool)
  .await
  .unwrap();

  let router = build_router(state.clone());
  let date_response = router
    .clone()
    .oneshot(
      request("GET", "/api/schedule?date=2026-03-18")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(date_response.status(), StatusCode::OK);
  assert_eq!(
    date_response.headers()["cache-control"],
    "public, max-age=120, stale-while-revalidate=300"
  );
  let date_etag = date_response.headers()["etag"].clone();
  let date_body = json_body(date_response).await;
  assert_eq!(date_body["type"], "date");
  assert_eq!(date_body["date"], "2026-03-18");
  assert_eq!(date_body["weekday"], "Wed");
  assert_eq!(date_body["override"]["reason"], "Exam period");
  assert_eq!(date_body["override"]["mode"], "modify");
  assert_eq!(date_body["override"]["source"], "manual");
  assert_eq!(date_body["periods"].as_array().unwrap().len(), 1);
  assert_eq!(date_body["periods"][0]["id"], 0);
  assert_eq!(date_body["periods"][0]["start_time"], "08:15");
  assert_eq!(date_body["periods"][0]["end_time"], "09:35");

  let not_modified = router
    .clone()
    .oneshot(
      request("GET", "/api/schedule?date=2026-03-18")
        .header("if-none-match", date_etag)
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(not_modified.status(), StatusCode::NOT_MODIFIED);
  assert_eq!(
    not_modified.headers()["cache-control"],
    "public, max-age=120, stale-while-revalidate=300"
  );

  // A write made outside the router must be visible after a previous read.
  sqlx::query("UPDATE date_overrides SET mode = 'empty' WHERE id = $1")
    .bind(override_id)
    .execute(pool)
    .await
    .unwrap();

  let week_response = router
    .oneshot(
      request("GET", "/api/schedule?anchor_date=2026-03-18&week_offset=0")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(week_response.status(), StatusCode::OK);
  assert_eq!(
    week_response.headers()["cache-control"],
    "public, max-age=120, stale-while-revalidate=300"
  );
  let week_body = json_body(week_response).await;
  assert_eq!(week_body["type"], "week");
  assert_eq!(week_body["days"].as_array().unwrap().len(), 7);
  assert_eq!(
    week_body["days"][2]["date"],
    NaiveDate::from_ymd_opt(2026, 3, 18).unwrap().to_string()
  );
  assert_eq!(week_body["days"][2]["override"]["reason"], "Exam period");
  assert_eq!(week_body["days"][2]["override"]["mode"], "empty");
  assert_eq!(week_body["days"][2]["periods"], serde_json::json!([]));
}

async fn seed_schedule(state: &planneriti_server_rust::http::AppState) {
  let now = Utc::now();
  state
    .database
    .update_default_schedule(
      &ScheduleSyncStateRow {
        import_id: "http-test".into(),
        published_at: now,
        last_checked_at: now,
      },
      &[
        SchedulePeriod::new(
          0,
          chrono::NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
          chrono::NaiveTime::from_hms_opt(9, 20, 0).unwrap(),
        )
        .unwrap(),
        SchedulePeriod::new(
          1,
          chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap(),
          chrono::NaiveTime::from_hms_opt(10, 50, 0).unwrap(),
        )
        .unwrap(),
      ],
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn default_schedule_and_plain_dates_are_served_from_the_database() {
  let (state, _pg) = common::state().await;
  seed_schedule(&state).await;
  let router = build_router(state);

  let default = router
    .clone()
    .oneshot(
      request("GET", "/api/schedule/default")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(default.status(), StatusCode::OK);
  assert_eq!(
    default.headers()["cache-control"],
    "public, max-age=120, stale-while-revalidate=300"
  );
  let body = json_body(default).await;
  assert_eq!(body.as_array().unwrap().len(), 2);
  assert_eq!(body[0]["id"], 0);
  assert_eq!(body[0]["start_time"], "08:00");
  assert_eq!(body[1]["end_time"], "10:50");

  let date = router
    .clone()
    .oneshot(
      request("GET", "/api/schedule?date=2026-03-17")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(date.status(), StatusCode::OK);
  assert_eq!(
    date.headers()["cache-control"],
    "public, max-age=120, stale-while-revalidate=300"
  );
  let etag = date.headers()["etag"].clone();
  let body = json_body(date).await;
  assert_eq!(body["type"], "date");
  assert_eq!(body["weekday"], "Tue");
  assert!(body["override"].is_null());
  assert_eq!(body["periods"].as_array().unwrap().len(), 2);
  assert_eq!(body["periods"][1]["id"], 1);

  let not_modified = router
    .clone()
    .oneshot(
      request("GET", "/api/schedule?date=2026-03-17")
        .header("if-none-match", etag)
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(not_modified.status(), StatusCode::NOT_MODIFIED);
  assert!(
    to_bytes(not_modified.into_body(), 1024)
      .await
      .unwrap()
      .is_empty()
  );
}

#[tokio::test]
async fn default_schedule_conditional_get_returns_not_modified() {
  let (state, _pg) = common::state().await;
  seed_schedule(&state).await;
  let router = build_router(state);

  let initial = router
    .clone()
    .oneshot(
      request("GET", "/api/schedule/default")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(initial.status(), StatusCode::OK);
  assert_eq!(
    initial.headers()["cache-control"],
    "public, max-age=120, stale-while-revalidate=300"
  );
  let etag = initial.headers()["etag"].clone();
  assert!(etag.to_str().unwrap().starts_with("W/\""));

  let conditional = router
    .oneshot(
      request("GET", "/api/schedule/default")
        .header("if-none-match", etag)
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(conditional.status(), StatusCode::NOT_MODIFIED);
  assert_eq!(
    conditional.headers()["cache-control"],
    "public, max-age=120, stale-while-revalidate=300"
  );
  assert!(
    to_bytes(conditional.into_body(), 1024)
      .await
      .unwrap()
      .is_empty()
  );
}

#[tokio::test]
async fn week_offsets_move_from_the_containing_monday_and_reject_overflow() {
  let (state, _pg) = common::state().await;
  seed_schedule(&state).await;
  let router = build_router(state);

  for (offset, first_day, last_day) in [
    (1, "2026-03-23", "2026-03-29"),
    (-1, "2026-03-09", "2026-03-15"),
  ] {
    let response = router
      .clone()
      .oneshot(
        request(
          "GET",
          &format!("/api/schedule?anchor_date=2026-03-18&week_offset={offset}"),
        )
        .body(Body::empty())
        .unwrap(),
      )
      .await
      .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let etag = response.headers()["etag"].clone();
    assert_eq!(
      response.headers()["cache-control"],
      "public, max-age=120, stale-while-revalidate=300"
    );
    let body = json_body(response).await;
    assert_eq!(body["type"], "week");
    let days = body["days"].as_array().unwrap();
    assert_eq!(days.len(), 7);
    assert_eq!(days[0]["date"], first_day);
    assert_eq!(days[6]["date"], last_day);
    assert!(days.iter().all(|day| day["override"].is_null()));

    let not_modified = router
      .clone()
      .oneshot(
        request(
          "GET",
          &format!("/api/schedule?anchor_date=2026-03-18&week_offset={offset}"),
        )
        .header("if-none-match", etag)
        .body(Body::empty())
        .unwrap(),
      )
      .await
      .unwrap();
    assert_eq!(not_modified.status(), StatusCode::NOT_MODIFIED);
  }

  let overflow = router
    .clone()
    .oneshot(
      request(
        "GET",
        "/api/schedule?anchor_date=9999-12-31&week_offset=100000000",
      )
      .body(Body::empty())
      .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(overflow.status(), StatusCode::BAD_REQUEST);
  assert_eq!(overflow.headers()["cache-control"], "no-store");
  let body = json_body(overflow).await;
  assert_eq!(body["code"], "BAD_REQUEST");
  assert_eq!(
    body["detail"],
    "The requested week is outside the supported date range"
  );
}

#[tokio::test]
async fn invalid_schedule_query_values_are_rejected() {
  let (state, _pg) = common::state().await;
  let router = build_router(state);
  for path in [
    "/api/schedule?date=not-a-date",
    "/api/schedule?anchor_date=not-a-date",
    "/api/schedule?anchor_date=2026-03-18&week_offset=not-a-number",
  ] {
    let response = router
      .clone()
      .oneshot(request("GET", path).body(Body::empty()).unwrap())
      .await
      .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{path}");
    assert_eq!(response.headers()["cache-control"], "no-store", "{path}");
    assert_eq!(json_body(response).await["code"], "BAD_REQUEST", "{path}");
  }
}

#[tokio::test]
async fn week_defaults_to_today_and_inactive_overrides_are_ignored() {
  let (state, _pg) = common::state().await;
  seed_schedule(&state).await;
  let pool = &state.database.0;
  sqlx::query(
    "INSERT INTO date_overrides (date, mode, reason, source, is_active)
     VALUES ('2026-03-19', 'empty', 'Disabled', 'manual', FALSE)",
  )
  .execute(pool)
  .await
  .unwrap();
  let router = build_router(state);

  let current_week = router
    .clone()
    .oneshot(request("GET", "/api/schedule").body(Body::empty()).unwrap())
    .await
    .unwrap();
  assert_eq!(current_week.status(), StatusCode::OK);
  assert_eq!(
    current_week.headers()["cache-control"],
    "public, max-age=120, stale-while-revalidate=300"
  );
  let body = json_body(current_week).await;
  assert_eq!(body["type"], "week");
  assert_eq!(body["days"].as_array().unwrap().len(), 7);

  let inactive = router
    .oneshot(
      request("GET", "/api/schedule?date=2026-03-19")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(inactive.status(), StatusCode::OK);
  let body = json_body(inactive).await;
  assert!(body["override"].is_null());
  assert_eq!(body["periods"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn public_and_protected_routes_use_independent_per_ip_quotas() {
  let (state, _pg) = common::state_with(|config| {
    for policy in [
      &mut config.http.rate_limits.general,
      &mut config.http.rate_limits.expensive,
    ] {
      policy.burst = 1.try_into().unwrap();
      policy.replenish = chrono::Duration::minutes(5);
    }
  })
  .await;
  let key = state.config.security.api_key.clone();
  let router = build_router(state);

  for (path, accepted) in [("/", StatusCode::OK), ("/health", StatusCode::OK)] {
    for (peer, forwarded, status) in [
      ("127.0.0.1:3000", "198.51.100.1", accepted),
      (
        "127.0.0.1:3001",
        "198.51.100.2",
        StatusCode::TOO_MANY_REQUESTS,
      ),
      ("127.0.0.2:3000", "198.51.100.1", accepted),
    ] {
      let peer = peer.parse::<SocketAddr>().unwrap();
      let response = router
        .clone()
        .oneshot(
          request("GET", path)
            .extension(ConnectInfo(peer))
            .header("x-forwarded-for", forwarded)
            .header("api-key", key.expose_secret())
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
      assert_eq!(response.status(), status, "{path} from {peer}");
      if status == StatusCode::TOO_MANY_REQUESTS {
        assert_eq!(response.headers()["cache-control"], "no-store");
        let retry_after = response.headers()["retry-after"]
          .to_str()
          .unwrap()
          .parse::<u64>()
          .unwrap();
        assert!((1..=300).contains(&retry_after));
      }
    }
  }
}

#[tokio::test]
async fn closed_database_returns_unavailable_only_from_readiness_route() {
  let (state, _pg) = common::state().await;
  let key = state.config.security.api_key.clone();
  state.database.close().await;
  let router = build_router(state);
  let health = router
    .clone()
    .oneshot(
      request("GET", "/health")
        .header("api-key", key.expose_secret())
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(health.status(), StatusCode::SERVICE_UNAVAILABLE);
  assert_eq!(health.headers()["cache-control"], "no-store");
  assert_eq!(json_body(health).await["code"], "DATABASE_UNAVAILABLE");

  let keepalive = router
    .oneshot(
      request("HEAD", "/api/keepalive")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(keepalive.status(), StatusCode::OK);
}
