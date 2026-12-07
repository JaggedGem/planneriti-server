use std::{sync::Arc, time::Duration};

use axum::{
  Router,
  extract::{DefaultBodyLimit, Request, State},
  http::{HeaderValue, Method, StatusCode, header, uri::Authority},
  middleware::{Next, from_fn, from_fn_with_state},
  response::{IntoResponse, Response},
};
use tokio::sync::Semaphore;
use tower_http::{
  compression::{
    CompressionLayer,
    predicate::{DefaultPredicate, Predicate, SizeAbove},
  },
  cors::CorsLayer,
  limit::RequestBodyLimitLayer,
  timeout::TimeoutLayer,
};

use crate::{
  config::{Config, authority_host},
  error::AppError,
  http::{AppState, routing::query_method},
};

async fn trusted_host(State(config): State<Arc<Config>>, request: Request, next: Next) -> Response {
  let hosts = request.headers().get_all(header::HOST);
  let mut values = hosts.iter();
  let authority = match values.next() {
    Some(value) if values.next().is_none() => value
      .to_str()
      .ok()
      .and_then(|value| value.parse::<Authority>().ok()),
    None => request.uri().authority().cloned(),
    _ => None,
  };
  let host = authority.as_ref().and_then(authority_host);
  // Absolute request targets and HTTP/2 authority must agree with Host.
  let consistent = request.uri().authority().is_none_or(|uri_authority| {
    authority.as_ref().is_some_and(|host_authority| {
      host_authority
        .as_str()
        .eq_ignore_ascii_case(uri_authority.as_str())
    })
  });
  let allowed = consistent
    && host.is_some_and(|host| {
      config.http.allowed_hosts.iter().any(|pattern| {
        pattern == &host
          || pattern.strip_prefix("*.").is_some_and(|suffix| {
            host
              .strip_suffix(suffix)
              .is_some_and(|prefix| prefix.ends_with('.') && prefix.len() > 1)
          })
      })
    });
  if !allowed {
    return AppError::InvalidHost.into_response();
  }
  next.run(request).await
}

const CACHE_CONTROL_NONE: &str = "no-store";
const CACHE_CONTROL_ROOT: &str = "public, max-age=86400";
const CACHE_CONTROL_STATIC: &str = "public, max-age=86400, stale-while-revalidate=604800";
const CACHE_CONTROL_SCHEDULE: &str = "public, max-age=120, stale-while-revalidate=300";
const CACHE_CONTROL_DOCUMENTS: &str = "public, max-age=300, stale-while-revalidate=600";

fn normalize_path(path: &str) -> &str {
  if path.len() > 1 {
    path.trim_end_matches('/')
  } else {
    path
  }
}

fn cache_control_for(method: &Method, path: &str) -> &'static str {
  if !matches!(*method, Method::GET | Method::HEAD) {
    return CACHE_CONTROL_NONE;
  }

  if path.starts_with("/auth") || path.starts_with("/secure") || path.starts_with("/admin") {
    return CACHE_CONTROL_NONE;
  }

  if path.starts_with("/api/schedule/exams")
    || path.starts_with("/api/schedule/theses")
    || path.starts_with("/api/schedule/grafic-pe")
  {
    return CACHE_CONTROL_DOCUMENTS;
  }

  match path {
    "/" => CACHE_CONTROL_ROOT,
    "/privacy" => CACHE_CONTROL_STATIC,
    "/api/keepalive" => CACHE_CONTROL_NONE,
    "/api/schedule" | "/api/schedule/default" => CACHE_CONTROL_SCHEDULE,
    _ => CACHE_CONTROL_NONE,
  }
}

async fn response_policy(
  State(config): State<Arc<Config>>,
  request: Request,
  next: Next,
) -> Response {
  let method = request.method().clone();
  let path = normalize_path(request.uri().path()).to_owned();
  let mut response = next.run(request).await;
  // Only successful responses (and 304 Not Modified) may be cached; everything
  // else falls back to no-store. Handlers that set their own policy win.
  let cacheable = response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED;
  let fallback = if cacheable {
    cache_control_for(&method, &path)
  } else {
    CACHE_CONTROL_NONE
  };
  let headers = response.headers_mut();
  headers.insert(
    "x-content-type-options",
    HeaderValue::from_static("nosniff"),
  );
  headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
  headers.insert("referrer-policy", HeaderValue::from_static("same-origin"));
  headers.insert(
    "content-security-policy",
    HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'; base-uri 'none'"),
  );
  if config.production {
    headers.insert(
      "strict-transport-security",
      HeaderValue::from_static("max-age=31536000; includeSubDomains"),
    );
  }
  if !cacheable || !headers.contains_key(header::CACHE_CONTROL) {
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(fallback));
  }
  response
}

async fn normalize_rejections(request: Request, next: Next) -> Response {
  let response = next.run(request).await;
  // Tower's limit and timeout layers produce empty/plain text rejections.
  // Normalize them through the same JSON contract as handler errors.
  match response.status() {
    StatusCode::PAYLOAD_TOO_LARGE => AppError::PayloadTooLarge.into_response(),
    StatusCode::REQUEST_TIMEOUT => AppError::RequestTimeout.into_response(),
    _ => response,
  }
}

async fn limit_concurrency(
  State(slots): State<Arc<Semaphore>>,
  request: Request,
  next: Next,
) -> Response {
  match slots.try_acquire() {
    Ok(_permit) => next.run(request).await,
    Err(_) => AppError::HttpBusy.into_response(),
  }
}

pub fn apply_policy(router: Router<AppState>, config: Arc<Config>) -> Router<AppState> {
  // Cross-origin credentialed access is granted to the exact frontend origin
  // only; without one, CORS stays disabled.
  let cors = CorsLayer::new()
    .allow_origin(tower_http::cors::AllowOrigin::list(
      config.http.frontend_origin.iter().cloned(),
    ))
    .allow_credentials(config.http.frontend_origin.is_some())
    .allow_methods([
      Method::GET,
      Method::HEAD,
      Method::POST,
      Method::PUT,
      Method::PATCH,
      Method::DELETE,
      Method::OPTIONS,
      query_method(),
    ])
    .allow_headers([
      header::CONTENT_TYPE,
      header::AUTHORIZATION,
      header::IF_NONE_MATCH,
      header::HeaderName::from_static("api-key"),
      header::HeaderName::from_static("x-csrf-token"),
      header::HeaderName::from_static("x-request-id"),
    ])
    .expose_headers([
      header::ETAG,
      header::RETRY_AFTER,
      header::HeaderName::from_static("x-request-id"),
    ]);
  router
    // The global limit already covers buffered and streamed request bodies.
    .layer(DefaultBodyLimit::disable())
    .layer(RequestBodyLimitLayer::new(config.http.max_body_bytes))
    .layer(TimeoutLayer::with_status_code(
      StatusCode::REQUEST_TIMEOUT,
      Duration::from_secs(config.http.request_timeout_secs),
    ))
    .layer(from_fn_with_state(
      Arc::new(Semaphore::new(64)),
      limit_concurrency,
    ))
    .layer(from_fn(normalize_rejections))
    .layer(CompressionLayer::new().compress_when(DefaultPredicate::new().and(SizeAbove::new(1024))))
    .layer(cors)
    .layer(from_fn_with_state(config.clone(), trusted_host))
    .layer(from_fn_with_state(config, response_policy))
}

#[cfg(test)]
mod tests {
  use pretty_assertions::assert_eq;

  use super::*;

  #[test]
  fn cache_control_policy_matches_endpoint_semantics() {
    for method in [Method::GET, Method::HEAD] {
      assert_eq!(cache_control_for(&method, "/"), CACHE_CONTROL_ROOT);
      assert_eq!(cache_control_for(&method, "/privacy"), CACHE_CONTROL_STATIC);
      assert_eq!(
        cache_control_for(&method, "/api/keepalive"),
        CACHE_CONTROL_NONE
      );
      assert_eq!(
        cache_control_for(&method, "/api/schedule"),
        CACHE_CONTROL_SCHEDULE
      );
      assert_eq!(
        cache_control_for(&method, "/api/schedule/default"),
        CACHE_CONTROL_SCHEDULE
      );
      assert_eq!(
        cache_control_for(&method, "/api/schedule/exams"),
        CACHE_CONTROL_DOCUMENTS
      );
      assert_eq!(
        cache_control_for(&method, "/api/schedule/theses/historic"),
        CACHE_CONTROL_DOCUMENTS
      );
      assert_eq!(
        cache_control_for(&method, "/api/schedule/grafic-pe"),
        CACHE_CONTROL_DOCUMENTS
      );
      assert_eq!(cache_control_for(&method, "/health"), CACHE_CONTROL_NONE);
      assert_eq!(cache_control_for(&method, "/admin"), CACHE_CONTROL_NONE);
      assert_eq!(
        cache_control_for(&method, "/auth/login"),
        CACHE_CONTROL_NONE
      );
      assert_eq!(cache_control_for(&method, "/missing"), CACHE_CONTROL_NONE);
    }

    for method in [Method::POST, Method::PUT, Method::DELETE] {
      assert_eq!(cache_control_for(&method, "/"), CACHE_CONTROL_NONE);
      assert_eq!(
        cache_control_for(&method, "/api/schedule"),
        CACHE_CONTROL_NONE
      );
    }
  }

  #[test]
  fn path_normalization_ignores_trailing_slashes() {
    assert_eq!(normalize_path("/"), "/");
    assert_eq!(normalize_path("/api/schedule/"), "/api/schedule");
    assert_eq!(
      normalize_path("/api/schedule/default/"),
      "/api/schedule/default"
    );
  }
}
