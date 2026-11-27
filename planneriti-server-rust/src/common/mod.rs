mod cache;
pub mod serde;

pub use cache::error::{CacheError, CacheResult};
pub use cache::etag::generate_etag;
