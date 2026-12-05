mod handlers;

use std::{net::IpAddr, sync::Arc};

use axum::{
  Router,
  routing::{get, post},
};
use axum_governor::GovernorLayer;
use reqwest::Method;

use crate::{
  config::Config,
  http::{
    AppState,
    middleware::{apply_admin_auth, apply_origin_policy, rate_limit::AdminSessionRateLimitLayer},
    routes::admin::handlers::{
      date_override::{
        bulk_delete, bulk_status, create, delete, get_override, list, query_list, update,
      },
      session::{get_session, login, logout},
    },
    routing::query,
  },
  services::admin::AdminAuthService,
};

pub fn router(
  admin: Arc<AdminAuthService>,
  config: Arc<Config>,
  admin_auth: GovernorLayer<IpAddr>,
  admin_session: AdminSessionRateLimitLayer,
) -> Router<AppState> {
  // Every admin route is browser-facing (cookie-authenticated), so all of them
  // enforce the trusted-origin policy on state-changing methods.
  let public_router = Router::<AppState>::new()
    .route("/login", post(login))
    .layer(admin_auth);

  let admin_override_router = Router::<AppState>::new()
    .route(
      "/overrides",
      query(query_list, &[Method::GET, Method::POST])
        .get(list)
        .post(create),
    )
    .route("/overrides/bulk-delete", post(bulk_delete))
    .route("/overrides/bulk-status", post(bulk_status))
    .route(
      "/overrides/{id}",
      get(get_override).patch(update).delete(delete),
    );

  let protected_router = apply_admin_auth(
    Router::<AppState>::new()
      .route("/session", get(get_session))
      .route("/logout", post(logout))
      .nest("/schedule", admin_override_router)
      .layer(admin_session.ip)
      .layer(admin_session.session_id),
    admin,
  );

  apply_origin_policy(public_router.merge(protected_router), config)
}
