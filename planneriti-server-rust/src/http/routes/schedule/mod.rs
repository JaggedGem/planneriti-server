mod handlers;

use axum::{Router, routing::get};

use crate::http::AppState;
use handlers::{default_schedule, schedule};

pub fn router() -> Router<AppState> {
  Router::new()
    .route("/", get(schedule))
    .route("/default", get(default_schedule))
}
