mod admin;
mod other;
mod root;

pub use admin::login;
pub use other::{favicon, health, keepalive, not_found};
pub use root::root;
