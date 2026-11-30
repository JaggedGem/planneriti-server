mod connection;
pub mod error;
mod health;
pub mod mapper;
mod migrations;
pub mod models;
pub mod repositories;

pub use error::{ConstraintKind, DatabaseError, DatabaseResult};
use sqlx::{Pool, Postgres};

#[derive(Debug, Clone)]
pub struct Database(pub Pool<Postgres>);
