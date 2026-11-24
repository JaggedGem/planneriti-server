use sqlx::Error as SqlxError;
use thiserror::Error;

use crate::domain::error::DomainError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstraintKind {
  Unique,
  ForeignKey,
  Check,
  Other,
}

#[derive(Debug, Error)]
pub enum DatabaseError {
  #[error("Invalid database pool configuration")]
  InvalidConfiguration,
  #[error("Database connection failed")]
  Connection {
    #[source]
    source: SqlxError,
  },

  #[error("Database connection pool timed out")]
  Timeout {
    #[source]
    source: SqlxError,
  },

  #[error("Database connection is unavailable")]
  Unavailable {
    #[source]
    source: SqlxError,
  },

  #[error("Database constraint violation: {kind:?}")]
  Constraint {
    kind: ConstraintKind,
    #[source]
    source: SqlxError,
  },

  #[error("Database query failed")]
  Query {
    #[source]
    source: SqlxError,
  },

  #[error("No periods provided for sync")]
  NoPeriods,

  #[error("Failed to convert database rows into domain representations")]
  Domain(#[from] DomainError),
}

impl From<SqlxError> for DatabaseError {
  fn from(error: SqlxError) -> Self {
    match &error {
      SqlxError::PoolTimedOut => Self::Timeout { source: error },

      SqlxError::PoolClosed | SqlxError::WorkerCrashed => Self::Unavailable { source: error },

      SqlxError::Io(_) | SqlxError::Tls(_) | SqlxError::Protocol(_) => {
        Self::Connection { source: error }
      }

      SqlxError::Database(db_error) => {
        // PostgreSQL query cancellation (including statement_timeout), and
        // SQLite busy/locked errors, are temporary resource failures.
        if matches!(db_error.code().as_deref(), Some("57014" | "5" | "6")) {
          return Self::Timeout { source: error };
        }

        let kind = if db_error.is_unique_violation() {
          ConstraintKind::Unique
        } else if db_error.is_foreign_key_violation() {
          ConstraintKind::ForeignKey
        } else if db_error.is_check_violation() {
          ConstraintKind::Check
        } else {
          return Self::Query { source: error };
        };

        Self::Constraint {
          kind,
          source: error,
        }
      }

      _ => Self::Query { source: error },
    }
  }
}

pub type DatabaseResult<T> = Result<T, DatabaseError>;
