mod handlers;

use std::sync::Arc;

use axum::{
  Router,
  routing::{get, post},
};

use crate::{
  http::{
    AppState,
    middleware::apply_admin_auth,
    routes::admin::handlers::{get_session, login, logout},
  },
  services::admin::AdminAuthService,
};

pub fn router(admin: Arc<AdminAuthService>) -> Router<AppState> {
  let public_router = Router::<AppState>::new().route("/login", post(login));

  let protected_router = Router::<AppState>::new()
    .route("/session", get(get_session))
    .route("/logout", post(logout));

  let protected_router = apply_admin_auth(protected_router, admin);

  public_router.merge(protected_router)
}
