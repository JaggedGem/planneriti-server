mod admin;
mod handlers;
mod protected;
mod public;

use axum::Router;

use crate::http::AppState;
pub use handlers::not_found;

pub fn public_router() -> Router<AppState> {
  public::router()
}

pub fn protected_router() -> Router<AppState> {
  protected::router()
}

pub fn admin_router() -> Router<AppState> {
  admin::router()
}
