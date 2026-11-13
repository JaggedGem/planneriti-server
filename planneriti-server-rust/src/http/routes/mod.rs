mod admin;
mod handlers;
mod protected;
mod public;
mod schedule;

use axum::Router;

use crate::http::AppState;
pub use handlers::not_found;

pub fn public_router<S>() -> Router<S>
where
  S: Clone + Send + Sync + 'static,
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
