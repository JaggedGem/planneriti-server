mod handlers;

use std::sync::Arc;

use axum::{
  Router,
  routing::{get, post},
};

use crate::{
  config::Config,
  http::{
    AppState,
    middleware::{apply_admin_auth, apply_origin_policy},
    routes::admin::handlers::{get_session, login, logout},
  },
  services::admin::AdminAuthService,
};

pub fn router(admin: Arc<AdminAuthService>, config: Arc<Config>) -> Router<AppState> {
  // Every admin route is browser-facing (cookie-authenticated), so all of them
  // enforce the trusted-origin policy on state-changing methods.
  let public_router = Router::<AppState>::new().route("/login", post(login));

  let protected_router = apply_admin_auth(
    Router::<AppState>::new()
      .route("/session", get(get_session))
      .route("/logout", post(logout)),
    admin,
  );

  apply_origin_policy(public_router.merge(protected_router), config)
}
