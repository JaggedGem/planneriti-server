use std::sync::Arc;

use axum::{
  Router,
  extract::{Request, State},
  middleware::{Next, from_fn_with_state},
  response::Response,
};
use secrecy::ExposeSecret;
use subtle::ConstantTimeEq;

use crate::{config::Config, error::AppError, http::AppState};

async fn require_api_key(
  State(config): State<Arc<Config>>,
  request: Request,
  next: Next,
) -> Result<Response, AppError> {
  let provided = request
    .headers()
    .get("api-key")
    .and_then(|val| val.to_str().ok())
    .ok_or(crate::error::AppError::Unauthorized)?;

  let expected = config.security.api_key.expose_secret().as_bytes();

  if request.headers().get_all("api-key").iter().count() == 1
    && provided.len() == expected.len()
    && bool::from(provided.as_bytes().ct_eq(expected))
  {
    Ok(next.run(request).await)
  } else {
    Err(crate::error::AppError::Unauthorized)
  }
}

pub fn apply_api_key_auth(router: Router<AppState>, config: Arc<Config>) -> Router<AppState> {
  router.route_layer(from_fn_with_state(config, require_api_key))
}
