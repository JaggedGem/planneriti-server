use axum::{Router, routing::get};

use crate::http::routes::handlers::login;

pub fn router<S>() -> Router<S>
where
  S: Clone + Send + Sync + 'static,
{
  Router::new().route("/admin", get(login))
}
