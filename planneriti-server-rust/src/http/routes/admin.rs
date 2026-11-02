use axum::{Router, routing::get};

use crate::http::{AppState, routes::handlers::login};

pub fn router() -> Router<AppState> {
  Router::new().route("/admin", get(login))
}
