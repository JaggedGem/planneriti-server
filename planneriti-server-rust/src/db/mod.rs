mod connection;
pub mod error;
mod health;
mod migrations;
mod transaction;
pub use transaction::DatabaseTransaction;
pub mod mapper;
pub mod models;
pub mod repositories;

pub use error::{ConstraintKind, DatabaseError, DatabaseResult};
use sqlx::{Pool, Postgres, Sqlite};

#[derive(Debug, Clone)]
pub enum Database {
  Postgres(Pool<Postgres>),
  SQLite(Pool<Sqlite>),
}
