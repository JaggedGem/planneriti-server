mod admin;
mod handlers;
mod protected;
mod public;
mod schedule;

use axum::Router;
use axum_governor::GovernorLayer;
use std::net::IpAddr;
use std::sync::Arc;

use crate::config::Config;
use crate::http::AppState;
use crate::http::middleware::rate_limit::AdminSessionRateLimitLayer;
use crate::services::admin::AdminAuthService;
pub use handlers::not_found;

pub fn public_router(general: GovernorLayer<IpAddr>) -> Router<AppState> {
  public::router(general)
}

pub fn protected_router(expensive: GovernorLayer<IpAddr>) -> Router<AppState> {
  protected::router(expensive)
}

pub fn admin_router(
  admin: Arc<AdminAuthService>,
  config: Arc<Config>,
  admin_auth: GovernorLayer<IpAddr>,
  admin_session: AdminSessionRateLimitLayer,
) -> Router<AppState> {
  admin::router(admin, config, admin_auth, admin_session)
}
