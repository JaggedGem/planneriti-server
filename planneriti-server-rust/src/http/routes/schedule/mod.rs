mod handlers;

use std::sync::Arc;

use axum::{Router, extract::FromRef, routing::get};

use crate::{db::Database, http::ScheduleState, services::schedule::ScheduleService};
use handlers::{default_schedule, schedule};

pub fn router<S>() -> Router<S>
where
  S: Clone + Send + Sync + 'static,
  Database: FromRef<S>,
  Arc<ScheduleService>: FromRef<S>,
  ScheduleState: FromRef<S>,
{
  Router::new()
    .route("/", get(schedule))
    .route("/default", get(default_schedule))
}
