mod middleware;
mod routes;

use std::sync::Arc;

use axum::Router;

use crate::db::Database;
use crate::http::middleware::apply_api_key_auth;
use crate::http::routes::{admin_router, protected_router, public_router};
use crate::{config::Config, http::routes::not_found};
use middleware::apply_observability;

#[derive(Clone)]
pub struct AppState {
  pub config: Arc<Config>,
  pub database: Database,
}

pub fn build_router(state: AppState) -> Router<()> {
  let public_router = public_router();

  let protected_router = apply_api_key_auth(protected_router(), state.clone());

  let admin_router = apply_api_key_auth(admin_router(), state.clone());

  let merged_router = public_router.merge(protected_router.merge(admin_router));

  apply_observability(merged_router.fallback(not_found)).with_state(state)
}
