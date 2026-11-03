use axum::{body::to_bytes, http::StatusCode, response::IntoResponse};
use planneriti_server_rust::{
  db::{ConstraintKind, DatabaseError},
  error::{AppError, NotFoundKind},
};
use serde_json::Value;

#[tokio::test]
async fn domain_errors_have_stable_status_codes_and_fastapi_details() {
  for (error, status, code, detail) in [
    (
      AppError::bad_request("Invalid date"),
      StatusCode::BAD_REQUEST,
      "BAD_REQUEST",
      "Invalid date",
    ),
    (
      AppError::validation("Invalid input"),
      StatusCode::UNPROCESSABLE_ENTITY,
      "VALIDATION_ERROR",
      "Invalid input",
    ),
    (
      AppError::InvalidCredentials,
      StatusCode::UNAUTHORIZED,
      "INVALID_CREDENTIALS",
      "Invalid credentials",
    ),
    (
      AppError::forbidden(),
      StatusCode::FORBIDDEN,
      "FORBIDDEN",
      "You do not have permission to perform this action",
    ),
    (
      AppError::conflict("Already exists"),
      StatusCode::CONFLICT,
      "CONFLICT",
      "Already exists",
    ),
    (
      AppError::not_found(NotFoundKind::Resource, None),
      StatusCode::NOT_FOUND,
      "RESOURCE_NOT_FOUND",
      "The requested resource does not exist",
    ),
    (
      AppError::internal("Database operation", io_error()),
      StatusCode::INTERNAL_SERVER_ERROR,
      "INTERNAL_ERROR",
      "An unexpected error occurred",
    ),
    (
      DatabaseError::Timeout {
        source: sqlx::Error::PoolTimedOut,
      }
      .into(),
      StatusCode::SERVICE_UNAVAILABLE,
      "DATABASE_TIMEOUT",
      "The service is temporarily unavailable",
    ),
    (
      DatabaseError::Connection {
        source: sqlx::Error::Io(io_error()),
      }
      .into(),
      StatusCode::SERVICE_UNAVAILABLE,
      "DATABASE_UNAVAILABLE",
      "The database is temporarily unavailable",
    ),
    (
      DatabaseError::Constraint {
        kind: ConstraintKind::Unique,
        source: sqlx::Error::Io(io_error()),
      }
      .into(),
      StatusCode::CONFLICT,
      "CONFLICT",
      "The requested operation conflicts with existing data",
    ),
    (
      DatabaseError::Constraint {
        kind: ConstraintKind::ForeignKey,
        source: sqlx::Error::Io(io_error()),
      }
      .into(),
      StatusCode::INTERNAL_SERVER_ERROR,
      "INTERNAL_ERROR",
      "An unexpected error occurred",
    ),
    (
      DatabaseError::Query {
        source: sqlx::Error::Io(io_error()),
      }
      .into(),
      StatusCode::INTERNAL_SERVER_ERROR,
      "INTERNAL_ERROR",
      "An unexpected error occurred",
    ),
  ] {
    let response = error.into_response();
    assert_eq!(response.status(), status);
    let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("secret-password"));
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["code"], code);
    assert_eq!(body["detail"], detail);
    assert_eq!(body["message"], detail);
  }
}

fn io_error() -> std::io::Error {
  std::io::Error::other("postgres://user:secret-password@private-host/database")
}
