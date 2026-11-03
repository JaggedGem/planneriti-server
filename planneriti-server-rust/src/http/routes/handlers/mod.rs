mod admin;
mod other;
mod root;
mod schedule;

pub use admin::login;
pub use other::{favicon, health, keepalive, not_found};
pub use root::root;
pub use schedule::schedule;
