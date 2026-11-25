mod admin;
mod handlers;
mod protected;
mod public;
mod schedule;

use axum::Router;
use axum::extract::FromRef;
use std::sync::Arc;

use crate::db::Database;
use crate::http::{AppState, ScheduleState};
use crate::services::schedule::ScheduleService;
pub use handlers::not_found;

impl FromRef<AppState> for Arc<ScheduleService> {
  fn from_ref(state: &AppState) -> Self {
    state.schedule.service.clone()
  }
}

pub fn public_router<S>() -> Router<S>
where
  S: Clone + Send + Sync + 'static,
  Database: FromRef<S>,
  Arc<ScheduleService>: FromRef<S>,
  ScheduleState: FromRef<S>,
{
  public::router()
}

pub fn protected_router() -> Router<AppState> {
  protected::router()
}

pub fn admin_router<S>() -> Router<S>
where
  S: Clone + Send + Sync + 'static,
{
  admin::router()
}
