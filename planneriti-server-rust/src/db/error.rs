use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DatabaseError {
  #[error("SQLite DB connection failed at path: {}", path.display())]
  BadPath { path: PathBuf },

  #[error("Database operation failed: {0}")]
  Sqlx(#[from] sqlx::Error),
}

pub type DatabaseResult<T> = Result<T, DatabaseError>;
