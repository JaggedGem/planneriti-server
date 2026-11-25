use axum::{
  Router,
  extract::FromRef,
  routing::{get, head},
};
use std::sync::Arc;

use crate::http::routes::schedule;
use crate::{db::Database, http::ScheduleState, services::schedule::ScheduleService};

use super::handlers::{favicon, keepalive, root};

pub fn router<S>() -> Router<S>
where
  S: Clone + Send + Sync + 'static,
  Database: FromRef<S>,
  Arc<ScheduleService>: FromRef<S>,
  ScheduleState: FromRef<S>,
{
  Router::new()
    .route("/", get(root))
    .route("/favicon.ico", get(favicon))
    .route("/api/keepalive", head(keepalive))
    .nest("/api/schedule", schedule::router())
}
