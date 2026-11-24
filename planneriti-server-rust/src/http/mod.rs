pub mod dto;
mod middleware;
mod routes;

use std::sync::Arc;

use axum::Router;
use axum::extract::FromRef;

use crate::db::Database;
use crate::http::middleware::apply_api_key_auth;
use crate::http::routes::{admin_router, protected_router, public_router};
use crate::services::schedule::ScheduleService;
use crate::services::schedule::cache::ScheduleCache;
use crate::{config::Config, http::routes::not_found};
use middleware::{apply_observability, apply_policy};

#[derive(Clone, FromRef)]
pub struct AppState {
  pub config: Arc<Config>,
  pub database: Database,
  pub schedule: ScheduleState,
}

#[derive(Clone, FromRef)]
pub struct ScheduleState {
  pub service: Arc<ScheduleService>,
  pub cache: ScheduleCache,
}

pub fn build_router(state: AppState) -> Router<()> {
  let public_router = public_router();

  let protected_router = apply_api_key_auth(protected_router(), state.config.clone());

  let admin_router = admin_router();

  let merged_router = public_router.merge(protected_router.merge(admin_router));

  let router = merged_router
    .fallback(not_found)
    .method_not_allowed_fallback(|| async { crate::error::AppError::MethodNotAllowed });
  apply_observability(apply_policy(router, state.config.clone())).with_state(state)
}

#[cfg(test)]
mod tests;
