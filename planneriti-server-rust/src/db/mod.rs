mod connection;
mod error;
mod health;

use sqlx::{Pool, Postgres, Sqlite};

#[derive(Debug, Clone)]
pub enum Database {
  Postgres(Pool<Postgres>),
  SQLite(Pool<Sqlite>),
}
