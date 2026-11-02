mod middleware;
mod routes;

use std::sync::Arc;

use axum::Router;

use crate::http::routes::{admin_router, protected_router, public_router};
use crate::{config::Config, http::routes::not_found};
use middleware::apply_observability;

#[derive(Clone)]
pub struct AppState {
  pub config: Arc<Config>,
}

pub fn build_router(state: AppState) -> Router {
  let public_router = public_router();
  let protected_router = protected_router();
  let admin_router = admin_router();

  let merged_router = public_router.merge(protected_router.merge(admin_router));

  apply_observability(merged_router.fallback(not_found).with_state(state))
}
