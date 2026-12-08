use axum::{body::to_bytes, http::StatusCode, response::IntoResponse};
use planneriti_server_rust::{
  db::{ConstraintKind, DatabaseError},
  domain::error::DomainError,
  error::{AppError, NotFoundKind},
  integrations::ceiti::error::CeitiError,
  services::schedule::ScheduleServiceError,
};
use pretty_assertions::assert_eq;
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
    (
      DatabaseError::ScheduleCandidateNotFound.into(),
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

#[tokio::test]
async fn remaining_error_variants_map_to_the_public_contract() {
  for (error, status, code, detail) in [
    (
      AppError::MethodNotAllowed,
      StatusCode::METHOD_NOT_ALLOWED,
      "METHOD_NOT_ALLOWED",
      "Method Not Allowed",
    ),
    (
      AppError::InvalidHost,
      StatusCode::BAD_REQUEST,
      "INVALID_HOST",
      "Invalid host header",
    ),
    (
      AppError::PayloadTooLarge,
      StatusCode::PAYLOAD_TOO_LARGE,
      "PAYLOAD_TOO_LARGE",
      "Request body too large",
    ),
    (
      AppError::RequestTimeout,
      StatusCode::REQUEST_TIMEOUT,
      "REQUEST_TIMEOUT",
      "Request timed out",
    ),
    (
      AppError::NotImplemented("Not ready"),
      StatusCode::NOT_IMPLEMENTED,
      "NOT_IMPLEMENTED",
      "Not ready",
    ),
    (
      AppError::not_found(NotFoundKind::Route, None),
      StatusCode::NOT_FOUND,
      "ROUTE_NOT_FOUND",
      "Not Found",
    ),
    (
      AppError::not_found(NotFoundKind::User, None),
      StatusCode::NOT_FOUND,
      "USER_NOT_FOUND",
      "The requested user does not exist",
    ),
    (
      AppError::bad_request("Bad input"),
      StatusCode::BAD_REQUEST,
      "BAD_REQUEST",
      "Bad input",
    ),
    (
      DatabaseError::InvalidConfiguration.into(),
      StatusCode::INTERNAL_SERVER_ERROR,
      "INTERNAL_ERROR",
      "An unexpected error occurred",
    ),
    (
      DatabaseError::Unavailable {
        source: sqlx::Error::PoolClosed,
      }
      .into(),
      StatusCode::SERVICE_UNAVAILABLE,
      "DATABASE_UNAVAILABLE",
      "The database is temporarily unavailable",
    ),
    (
      DatabaseError::NoPeriods.into(),
      StatusCode::BAD_GATEWAY,
      "UPSTREAM_ERROR",
      "An upstream dependency didn't return the expected data",
    ),
    (
      DatabaseError::Domain(DomainError::InvalidScheduleResponse).into(),
      StatusCode::INTERNAL_SERVER_ERROR,
      "INTERNAL_ERROR",
      "An unexpected error occurred",
    ),
    (
      AppError::CeitiApi(CeitiError::InvalidJson { error: None }),
      StatusCode::BAD_GATEWAY,
      "UPSTREAM_ERROR",
      "Received an invalid or unreadable response from an upstream dependency",
    ),
    (
      AppError::CeitiApi(CeitiError::RequestFailed { error: None }),
      StatusCode::BAD_GATEWAY,
      "UPSTREAM_ERROR",
      "Failed to connect to an upstream dependency",
    ),
    (
      AppError::ScheduleService(ScheduleServiceError::Database(DatabaseError::Query {
        source: sqlx::Error::RowNotFound,
      })),
      StatusCode::INTERNAL_SERVER_ERROR,
      "INTERNAL_ERROR",
      "An unexpected error occurred",
    ),
    (
      AppError::ScheduleService(ScheduleServiceError::Ceiti(CeitiError::RequestFailed {
        error: None,
      })),
      StatusCode::BAD_GATEWAY,
      "UPSTREAM_ERROR",
      "Failed to connect to an upstream dependency",
    ),
    (
      AppError::ScheduleService(ScheduleServiceError::Domain(
        DomainError::InvalidScheduleResponse,
      )),
      StatusCode::INTERNAL_SERVER_ERROR,
      "INTERNAL_ERROR",
      "An unexpected error occurred",
    ),
    (
      AppError::from(DomainError::InvalidEtag),
      StatusCode::INTERNAL_SERVER_ERROR,
      "INTERNAL_ERROR",
      "An unexpected error occurred",
    ),
  ] {
    let response = error.into_response();
    assert_eq!(response.status(), status, "{code}");
    let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["code"], code);
    assert_eq!(body["detail"], detail);
    assert_eq!(body["message"], detail);
  }
}

#[tokio::test]
async fn date_override_errors_return_stable_codes_and_redact_internal_details() {
  use planneriti_server_rust::services::schedule::error::DateOverrideServiceError;

  for (error, status, code) in [
    (
      AppError::from(DatabaseError::DateOverrideAlreadyExists),
      StatusCode::CONFLICT,
      "DATE_OVERRIDE_ALREADY_EXISTS",
    ),
    (
      AppError::from(DateOverrideServiceError::from(
        DatabaseError::DateOverrideAlreadyExists,
      )),
      StatusCode::CONFLICT,
      "DATE_OVERRIDE_ALREADY_EXISTS",
    ),
    (
      AppError::from(DateOverrideServiceError::from(DatabaseError::from(
        sqlx::Error::Io(io_error()),
      ))),
      StatusCode::SERVICE_UNAVAILABLE,
      "DATABASE_UNAVAILABLE",
    ),
    (
      AppError::from(DateOverrideServiceError::from(DatabaseError::Domain(
        DomainError::InvalidPeriodNumber,
      ))),
      StatusCode::INTERNAL_SERVER_ERROR,
      "INTERNAL_ERROR",
    ),
  ] {
    let response = error.into_response();
    assert_eq!(response.status(), status);
    let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("secret-password"));
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["code"], code);
    assert_eq!(body["detail"], body["message"]);
  }
}

#[tokio::test]
async fn admin_auth_errors_keep_database_failures_and_private_sources_out_of_responses() {
  use planneriti_server_rust::services::admin::error::AdminAuthServiceError;

  for (error, status, code) in [
    (
      AdminAuthServiceError::from(DatabaseError::from(sqlx::Error::Io(io_error()))),
      StatusCode::SERVICE_UNAVAILABLE,
      "DATABASE_UNAVAILABLE",
    ),
    (
      AdminAuthServiceError::from(DomainError::InvalidPeriodNumber),
      StatusCode::INTERNAL_SERVER_ERROR,
      "INTERNAL_ERROR",
    ),
    (
      AdminAuthServiceError::PasswordChecksBusy,
      StatusCode::SERVICE_UNAVAILABLE,
      "SERVICE_UNAVAILABLE",
    ),
  ] {
    let response = AppError::from(error).into_response();
    assert_eq!(response.status(), status);
    let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("secret-password"));
    assert_eq!(
      serde_json::from_slice::<Value>(&bytes).unwrap()["code"],
      code
    );
  }
}
