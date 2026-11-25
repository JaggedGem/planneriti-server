mod categorized;
mod schedule;

use axum_extra::headers::ETag;
pub use schedule::{default_schedule, schedule};

use crate::http::dto::schedule::ByDateResponse;

pub struct CachedDate {
  pub response: ByDateResponse,
  pub etag: Option<ETag>,
}
