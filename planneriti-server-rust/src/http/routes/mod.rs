mod admin;
mod handlers;
mod protected;
mod public;
mod schedule;

use axum::Router;
use axum::extract::FromRef;
use std::sync::Arc;

use crate::config::Config;
use crate::db::Database;
use crate::http::AppState;
use crate::services::admin::AdminAuthService;
use crate::services::schedule::ScheduleService;
pub use handlers::not_found;

pub fn public_router<S>() -> Router<S>
where
  S: Clone + Send + Sync + 'static,
  Database: FromRef<S>,
  Arc<ScheduleService>: FromRef<S>,
{
  public::router()
}

pub fn protected_router() -> Router<AppState> {
  protected::router()
}

pub fn admin_router(admin: Arc<AdminAuthService>, config: Arc<Config>) -> Router<AppState> {
  admin::router(admin, config)
}
