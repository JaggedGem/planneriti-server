use std::sync::Arc;

use axum::{
  Router,
  extract::{Request, State},
  http::{Uri, header, uri::Authority},
  middleware::{Next, from_fn_with_state},
  response::Response,
};

use crate::{
  config::{Config, authority_host},
  error::AppError,
  http::AppState,
};

fn is_state_changing(method: &axum::http::Method) -> bool {
  matches!(
    *method,
    axum::http::Method::POST
      | axum::http::Method::PUT
      | axum::http::Method::PATCH
      | axum::http::Method::DELETE
  )
}

/// Fallback used only in development, when `FRONTEND_ORIGIN` is not configured:
/// the request must originate from the server's own host (and port) over plain
/// HTTP, which browsers express by sending an `Origin` authority equal to
/// `Host`.
fn is_same_origin_with_host<B>(request: &Request<B>, origin: &header::HeaderValue) -> bool {
  let origin = origin
    .to_str()
    .ok()
    .filter(|origin| !origin.ends_with('/') && !origin.contains('#'))
    .and_then(|value| value.parse::<Uri>().ok())
    .filter(|uri| uri.scheme_str() == Some("http") && uri.path() == "/" && uri.query().is_none())
    .and_then(|uri| uri.authority().cloned())
    .filter(|authority| authority_host(authority).is_some());

  let host = request
    .headers()
    .get(header::HOST)
    .and_then(|value| value.to_str().ok())
    .and_then(|value| value.parse::<Authority>().ok())
    .or_else(|| request.uri().authority().cloned());

  match (origin, host) {
    (Some(origin), Some(host)) => origin.as_str().eq_ignore_ascii_case(host.as_str()),
    _ => false,
  }
}

/// CSRF defense for cookie-authenticated routes: state-changing methods must
/// carry exactly one `Origin` header that matches the trusted frontend origin
/// (or, in development without `FRONTEND_ORIGIN`, the server's
/// own host). Requests without an `Origin` are rejected, since browsers always
/// send one with state-changing requests.
async fn require_trusted_origin(
  State(config): State<Arc<Config>>,
  request: Request,
  next: Next,
) -> Result<Response, AppError> {
  if is_state_changing(request.method()) {
    let mut origins = request.headers().get_all(header::ORIGIN).iter();
    let trusted = match (origins.next(), origins.next()) {
      (Some(origin), None) => match config.http.frontend_origin.as_ref() {
        Some(frontend) => origin.as_bytes().eq_ignore_ascii_case(frontend.as_bytes()),
        None if !config.production => is_same_origin_with_host(&request, origin),
        None => false,
      },
      // Missing or duplicated: reject.
      _ => false,
    };

    if !trusted {
      return Err(AppError::InvalidOrigin);
    }
  }

  Ok(next.run(request).await)
}

pub fn apply_origin_policy(router: Router<AppState>, config: Arc<Config>) -> Router<AppState> {
  router.route_layer(from_fn_with_state(config, require_trusted_origin))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn only_state_changing_methods_require_an_origin() {
    for method in [
      axum::http::Method::POST,
      axum::http::Method::PUT,
      axum::http::Method::PATCH,
      axum::http::Method::DELETE,
    ] {
      assert!(is_state_changing(&method), "{method}");
    }
    for method in [
      axum::http::Method::GET,
      axum::http::Method::HEAD,
      axum::http::Method::OPTIONS,
    ] {
      assert!(!is_state_changing(&method), "{method}");
    }
  }

  #[test]
  fn same_origin_fallback_matches_authority_case_insensitively() {
    let origin = header::HeaderValue::from_static("http://LocalHost:3000");
    let request = Request::builder()
      .header(header::HOST, "localhost:3000")
      .body(())
      .unwrap();
    assert!(is_same_origin_with_host(&request, &origin));

    for (origin, host) in [
      ("http://localhost:3001", "localhost:3000"),
      ("http://evil.example", "localhost:3000"),
      ("https://localhost:3000", "localhost:3000"),
      ("file://localhost", "localhost"),
    ] {
      let origin = header::HeaderValue::from_static(origin);
      let request = Request::builder()
        .header(header::HOST, host)
        .body(())
        .unwrap();
      assert!(!is_same_origin_with_host(&request, &origin), "{origin:?}");
    }
  }

  #[test]
  fn same_origin_fallback_rejects_missing_host() {
    let origin = header::HeaderValue::from_static("http://localhost:3000");
    let request = Request::builder().body(()).unwrap();
    assert!(!is_same_origin_with_host(&request, &origin));
  }
}
