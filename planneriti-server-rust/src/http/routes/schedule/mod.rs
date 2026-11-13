mod handlers;

use axum::{Router, routing::get};

use handlers::{default_schedule, schedule};

use crate::http::routes::schedule::handlers::by_date;

pub fn router<S>() -> Router<S>
where
  S: Clone + Send + Sync + 'static,
{
  Router::new()
    .route("/", get(schedule))
    .route("/default", get(default_schedule))
    .route("/date/{date}", get(by_date))
}
