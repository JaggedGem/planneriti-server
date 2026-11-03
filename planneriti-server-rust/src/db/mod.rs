mod connection;
pub mod error;
mod health;

pub use error::{ConstraintKind, DatabaseError, DatabaseResult};
use sqlx::{Pool, Postgres, Sqlite};

#[derive(Debug, Clone)]
pub enum Database {
  Postgres(Pool<Postgres>),
  SQLite(Pool<Sqlite>),
}
