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

  #[error("Failed to create a override because an override for that date already exists")]
  DateOverrideAlreadyExists,

  #[error("Schedule Candidate not found")]
  ScheduleCandidateNotFound,

  #[error("Contributor not found")]
  ContributorNotFound,

  #[error("Consensus round is missing, closed, or outside its collection window")]
  ConsensusRoundNotOpen,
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
        // PostgreSQL query cancellation (including statement_timeout) is a
        // temporary resource failure.
        if matches!(db_error.code().as_deref(), Some("57014")) {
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

#[cfg(test)]
mod tests {
  use std::{borrow::Cow, error::Error as _, fmt};

  use pretty_assertions::assert_eq;
  use sqlx::{Error as SqlxError, error::ErrorKind};

  use super::*;

  #[derive(Debug)]
  struct FakeDatabaseError {
    code: Option<&'static str>,
  }

  impl fmt::Display for FakeDatabaseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
      write!(formatter, "fake database error")
    }
  }

  impl std::error::Error for FakeDatabaseError {}

  impl sqlx::error::DatabaseError for FakeDatabaseError {
    fn message(&self) -> &str {
      "fake database error"
    }

    fn code(&self) -> Option<Cow<'_, str>> {
      self.code.map(Cow::Borrowed)
    }

    fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
      self
    }

    fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
      self
    }

    fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
      self
    }

    fn kind(&self) -> ErrorKind {
      match self.code {
        Some("23505") => ErrorKind::UniqueViolation,
        Some("23503") => ErrorKind::ForeignKeyViolation,
        Some("23514") => ErrorKind::CheckViolation,
        _ => ErrorKind::Other,
      }
    }
  }

  fn database_error(code: &'static str) -> DatabaseError {
    SqlxError::Database(Box::new(FakeDatabaseError { code: Some(code) })).into()
  }

  #[test]
  fn classifies_pool_and_connection_failures() {
    assert!(matches!(
      DatabaseError::from(SqlxError::PoolTimedOut),
      DatabaseError::Timeout { .. }
    ));
    for error in [SqlxError::PoolClosed, SqlxError::WorkerCrashed] {
      assert!(matches!(
        DatabaseError::from(error),
        DatabaseError::Unavailable { .. }
      ));
    }
    for error in [
      SqlxError::Io(std::io::Error::other("io")),
      SqlxError::Tls(Box::new(std::io::Error::other("tls"))),
      SqlxError::Protocol("protocol".into()),
    ] {
      assert!(matches!(
        DatabaseError::from(error),
        DatabaseError::Connection { .. }
      ));
    }
  }

  #[test]
  fn classifies_unexpected_query_failures() {
    for error in [
      SqlxError::RowNotFound,
      SqlxError::InvalidArgument("invalid".into()),
      SqlxError::ColumnNotFound("missing".into()),
      SqlxError::TypeNotFound {
        type_name: "missing".into(),
      },
    ] {
      assert!(matches!(
        DatabaseError::from(error),
        DatabaseError::Query { .. }
      ));
    }
  }

  #[test]
  fn treats_query_cancellation_as_timeout() {
    assert!(matches!(
      database_error("57014"),
      DatabaseError::Timeout { .. }
    ));
  }

  #[test]
  fn classifies_constraint_violations() {
    for (code, expected) in [
      ("23505", ConstraintKind::Unique),
      ("23503", ConstraintKind::ForeignKey),
      ("23514", ConstraintKind::Check),
    ] {
      assert!(matches!(
        database_error(code),
        DatabaseError::Constraint { kind, .. } if kind == expected
      ));
    }
    assert!(matches!(
      database_error("99999"),
      DatabaseError::Query { .. }
    ));
  }

  #[test]
  fn messages_are_stable_and_hide_sources() {
    for (error, expected) in [
      (
        DatabaseError::InvalidConfiguration,
        "Invalid database pool configuration",
      ),
      (DatabaseError::NoPeriods, "No periods provided for sync"),
    ] {
      assert_eq!(error.to_string(), expected);
      assert!(
        error.source().is_none(),
        "{expected} unexpectedly had a source"
      );
    }
    let error = DatabaseError::Domain(DomainError::InvalidScheduleResponse);
    assert_eq!(
      error.to_string(),
      "Failed to convert database rows into domain representations"
    );
    assert!(error.source().is_some());
    let error = database_error("99999");
    assert_eq!(error.to_string(), "Database query failed");
    assert!(format!("{error:?}").contains("FakeDatabaseError"));
  }
}
