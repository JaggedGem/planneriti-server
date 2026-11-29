use std::sync::Arc;

use axum::{
  Router,
  extract::{Request, State},
  middleware::{Next, from_fn_with_state},
  response::Response,
};
use axum_extra::extract::CookieJar;
use secrecy::SecretString;

use crate::{error::AppError, http::AppState, services::admin::AdminAuthService};

const ADMIN_SESSION_COOKIE: &str = "__Host-admin_session";

async fn require_admin_auth(
  State(admin): State<Arc<AdminAuthService>>,
  jar: CookieJar,
  mut request: Request,
  next: Next,
) -> Result<Response, AppError> {
  let provided = jar
    .get(ADMIN_SESSION_COOKIE)
    .map(|cookie| SecretString::from(cookie.value().to_owned()))
    .ok_or(AppError::AdminSessionRequired)?;

  let session = admin.authenticate(&provided).await?;

  request.extensions_mut().insert(session);

  Ok(next.run(request).await)
}

pub fn apply_admin_auth(
  router: Router<AppState>,
  admin: Arc<AdminAuthService>,
) -> Router<AppState> {
  router.route_layer(from_fn_with_state(admin, require_admin_auth))
}
