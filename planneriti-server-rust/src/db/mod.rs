mod connection;
mod error;

use sqlx::{Pool, Postgres, Sqlite};

#[derive(Debug, Clone)]
pub enum Database {
  Postgres(Pool<Postgres>),
  SQLite(Pool<Sqlite>),
}
