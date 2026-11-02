mod handlers;

use std::sync::Arc;

use axum::{Router, routing::get};
use handlers::*;

use crate::config::Config;

#[derive(Clone)]
pub struct AppState {
  pub config: Arc<Config>,
}

pub fn build_router(app_state: AppState) -> Router {
  Router::new().with_state(app_state).route("/", get(root))
}

pub fn shutdown_signal() {}
