use std::{sync::Arc, time::Duration};

use axum::{
  Router,
  extract::{Request, State},
  http::{HeaderValue, Method, StatusCode, header, uri::Authority},
  middleware::{Next, from_fn, from_fn_with_state},
  response::{IntoResponse, Response},
};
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
  http::AppState,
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

async fn response_policy(
  State(config): State<Arc<Config>>,
  request: Request,
  next: Next,
) -> Response {
  let public_root =
    matches!(*request.method(), Method::GET | Method::HEAD) && request.uri().path() == "/";
  let mut response = next.run(request).await;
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
  let cacheable = public_root && response.status().is_success();
  response.headers_mut().insert(
    header::CACHE_CONTROL,
    HeaderValue::from_static(if cacheable {
      "public, max-age=300"
    } else {
      "no-store"
    }),
  );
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

pub fn apply_policy(router: Router<AppState>, config: Arc<Config>) -> Router<AppState> {
  let cors = CorsLayer::new()
    .allow_origin(config.http.allowed_origins.clone())
    .allow_credentials(!config.http.allowed_origins.is_empty())
    .allow_methods([
      Method::GET,
      Method::HEAD,
      Method::POST,
      Method::PUT,
      Method::DELETE,
      Method::OPTIONS,
    ])
    .allow_headers([
      header::CONTENT_TYPE,
      header::AUTHORIZATION,
      header::HeaderName::from_static("api-key"),
      header::HeaderName::from_static("x-csrf-token"),
      header::HeaderName::from_static("x-request-id"),
    ])
    .expose_headers([header::HeaderName::from_static("x-request-id")]);
  router
    .layer(RequestBodyLimitLayer::new(config.http.max_body_bytes))
    .layer(TimeoutLayer::with_status_code(
      StatusCode::REQUEST_TIMEOUT,
      Duration::from_secs(config.http.request_timeout_secs),
    ))
    .layer(from_fn(normalize_rejections))
    .layer(CompressionLayer::new().compress_when(DefaultPredicate::new().and(SizeAbove::new(1024))))
    .layer(cors)
    .layer(from_fn_with_state(config.clone(), trusted_host))
    .layer(from_fn_with_state(config, response_policy))
}
