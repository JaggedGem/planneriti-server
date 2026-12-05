mod cookies;
pub mod dto;
mod extractors;
mod middleware;
mod routes;
mod routing;

use std::sync::Arc;

use axum::Router;
use axum::extract::FromRef;

use crate::db::Database;
use crate::http::middleware::apply_api_key_auth;
use crate::http::middleware::rate_limit::RateLimitLayers;
use crate::http::routes::{admin_router, protected_router, public_router};
use crate::services::admin::AdminAuthService;
use crate::services::schedule::{DateOverrideService, ScheduleService};
use crate::{config::Config, http::routes::not_found};
use middleware::{apply_observability, apply_policy};

#[derive(Clone)]
pub struct ScheduleState {
  pub service: Arc<ScheduleService>,
  pub overrides: Arc<DateOverrideService>,
}

#[derive(Clone, FromRef)]
pub struct AppState {
  pub config: Arc<Config>,
  pub database: Database,
  pub schedule: ScheduleState,
  pub admin: Arc<AdminAuthService>,
}

pub fn build_router(state: AppState) -> Router<()> {
  let rate_limits = RateLimitLayers::new(
    &state.config.http.rate_limits,
    &state.config.http.trusted_proxy_ips,
  );

  let public_router = public_router(rate_limits.general.clone());

  // The API key guards server-to-server traffic only. Admin routes are
  // browser-facing and rely on session cookies plus the trusted-origin policy,
  // so they must not inherit the API key requirement.
  let protected_router = apply_api_key_auth(
    protected_router(rate_limits.expensive.clone()),
    state.config.clone(),
  );

  let admin_router = admin_router(
    state.admin.clone(),
    state.config.clone(),
    rate_limits.admin_auth.clone(),
    rate_limits.admin_session.clone(),
  );

  let merged_router = public_router
    .merge(protected_router)
    .nest("/admin", admin_router);

  let router = merged_router
    .fallback(not_found)
    .method_not_allowed_fallback(|| async { crate::error::AppError::MethodNotAllowed });
  apply_observability(apply_policy(router, state.config.clone())).with_state(state)
}

#[cfg(test)]
mod tests;
