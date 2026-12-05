use std::error::Error as StdError;

use crate::{
  db::{ConstraintKind, DatabaseError},
  domain::error::DomainError,
  integrations::ceiti::error::CeitiError,
  services::{
    admin::error::AdminAuthServiceError,
    schedule::{ScheduleServiceError, error::DateOverrideServiceError},
  },
};
use axum::{
  Json,
  http::{HeaderMap, HeaderValue, StatusCode},
  response::{IntoResponse, Response},
};
use axum_extra::{extract::cookie::Cookie, headers::HeaderMapExt};
use reqwest::header::SET_COOKIE;
use serde::Serialize;
use thiserror::Error;

type BoxError = Box<dyn StdError + Send + Sync>;

fn format_error_chain(error: &dyn StdError) -> String {
  let mut parts = vec![error.to_string()];
  let mut source = error.source();

  while let Some(current) = source {
    parts.push(current.to_string());
    source = current.source();
  }

  parts.join(" -> ")
}

// Public error codes returned to API clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
  MethodNotAllowed,
  InvalidHost,
  InvalidOrigin,
  PayloadTooLarge,
  RequestTimeout,
  NotImplemented,
  RouteNotFound,
  UserNotFound,
  ResourceNotFound,
  BadRequest,
  ValidationError,
  InvalidCredentials,
  Unauthorized,
  Forbidden,
  Conflict,
  InternalError,
  UpstreamError,
  DateOverrideAlreadyExists,
  EmptyUpdate,

  // Body related
  InvalidStructure,
  InvalidJson,
  UnsupportedMediaType,
  Unreadable,

  // Database
  DatabaseUnavailable,
  DatabaseTimeout,
}

// Used to distinguish different 404 errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotFoundKind {
  Route,
  User,
  Resource,
}

// Defines the public JSON error response.
#[derive(Debug, Serialize)]
struct ErrorBody {
  code: ErrorCode,
  message: String,
  detail: String,
}

// Represents errors inside the application.
#[derive(Debug, Error)]
pub enum AppError {
  #[error("Method not allowed")]
  MethodNotAllowed,
  #[error("Invalid host header")]
  InvalidHost,
  #[error("Cross-origin request blocked")]
  InvalidOrigin,
  #[error("Request body too large")]
  PayloadTooLarge,
  #[error("Request timed out")]
  RequestTimeout,
  #[error("{0}")]
  NotImplemented(&'static str),

  #[error("Resource not found")]
  NotFound {
    kind: NotFoundKind,
    message: Option<String>,
  },

  #[error("Bad request: {message}")]
  BadRequest { message: String },

  #[error("Validation failed: {message}")]
  Validation { message: String },

  #[error("Invalid credentials")]
  InvalidCredentials,

  #[error("Unauthorized")]
  Unauthorized,

  #[error("Admin authentication required")]
  AdminSessionRequired,

  #[error("Forbidden")]
  Forbidden,

  #[error("Conflict: {message}")]
  Conflict { message: String },

  #[error("{context}: {source}")]
  Internal {
    context: &'static str,
    #[source]
    source: BoxError,
  },

  // Database
  #[error("Database operation failed")]
  Database(#[from] DatabaseError),

  // API
  #[error("The call to the CEITI API failed")]
  CeitiApi(#[from] CeitiError),

  #[error("Failed to retrieve the default schedule")]
  ScheduleService(#[from] ScheduleServiceError),

  #[error("Failed to retrieve the overrides")]
  DateOverrideService(#[from] DateOverrideServiceError),

  #[error(transparent)]
  RequestBody(#[from] RequestBodyError),
}

#[derive(Debug, Error)]
pub enum RequestBodyError {
  #[error("The request body does not match the expected structure")]
  InvalidStructure,

  #[error("The request body contains invalid JSON")]
  InvalidJson,

  #[error("The request content type is not supported")]
  UnsupportedMediaType,

  #[error("The request body could not be read")]
  Unreadable,
}

impl RequestBodyError {
  fn response_parts(self) -> (StatusCode, ErrorCode, String) {
    let (status, code) = match self {
      Self::InvalidStructure => (
        StatusCode::UNPROCESSABLE_ENTITY,
        ErrorCode::InvalidStructure,
      ),
      Self::InvalidJson => (StatusCode::BAD_REQUEST, ErrorCode::InvalidJson),
      Self::UnsupportedMediaType => (
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        ErrorCode::UnsupportedMediaType,
      ),
      Self::Unreadable => (StatusCode::BAD_REQUEST, ErrorCode::Unreadable),
    };

    (status, code, self.to_string())
  }
}

impl AppError {
  // Constructors
  pub fn not_found(kind: NotFoundKind, message: Option<String>) -> Self {
    Self::NotFound { kind, message }
  }

  pub fn bad_request(message: impl Into<String>) -> Self {
    Self::BadRequest {
      message: message.into(),
    }
  }

  pub fn validation(message: impl Into<String>) -> Self {
    Self::Validation {
      message: message.into(),
    }
  }

  pub fn forbidden() -> Self {
    Self::Forbidden
  }

  pub fn conflict(message: impl Into<String>) -> Self {
    Self::Conflict {
      message: message.into(),
    }
  }

  pub fn internal(context: &'static str, source: impl StdError + Send + Sync + 'static) -> Self {
    Self::Internal {
      context,
      source: Box::new(source),
    }
  }

  // Convert an application error into its public
  // HTTP status, error code, and message.
  fn response_parts(self) -> (StatusCode, ErrorCode, String) {
    match self {
      Self::MethodNotAllowed => (
        StatusCode::METHOD_NOT_ALLOWED,
        ErrorCode::MethodNotAllowed,
        "Method Not Allowed".into(),
      ),
      Self::InvalidHost => (
        StatusCode::BAD_REQUEST,
        ErrorCode::InvalidHost,
        "Invalid host header".into(),
      ),
      Self::InvalidOrigin => (
        StatusCode::FORBIDDEN,
        ErrorCode::InvalidOrigin,
        "Cross-origin request blocked".into(),
      ),
      Self::PayloadTooLarge => (
        StatusCode::PAYLOAD_TOO_LARGE,
        ErrorCode::PayloadTooLarge,
        "Request body too large".into(),
      ),
      Self::RequestTimeout => (
        StatusCode::REQUEST_TIMEOUT,
        ErrorCode::RequestTimeout,
        "Request timed out".into(),
      ),
      Self::NotImplemented(message) => (
        StatusCode::NOT_IMPLEMENTED,
        ErrorCode::NotImplemented,
        message.into(),
      ),
      Self::NotFound { kind, message } => {
        let (code, default_message) = match kind {
          NotFoundKind::Route => (ErrorCode::RouteNotFound, "Not Found"),
          NotFoundKind::User => (ErrorCode::UserNotFound, "The requested user does not exist"),
          NotFoundKind::Resource => (
            ErrorCode::ResourceNotFound,
            "The requested resource does not exist",
          ),
        };

        (
          StatusCode::NOT_FOUND,
          code,
          message.unwrap_or_else(|| default_message.to_owned()),
        )
      }

      Self::BadRequest { message } => (StatusCode::BAD_REQUEST, ErrorCode::BadRequest, message),

      Self::Validation { message } => (
        StatusCode::UNPROCESSABLE_ENTITY,
        ErrorCode::ValidationError,
        message,
      ),

      Self::InvalidCredentials => (
        StatusCode::UNAUTHORIZED,
        ErrorCode::InvalidCredentials,
        "Invalid credentials".to_owned(),
      ),

      Self::Unauthorized => (
        StatusCode::UNAUTHORIZED,
        ErrorCode::Unauthorized,
        "Invalid or missing API key".to_owned(),
      ),

      Self::AdminSessionRequired => (
        StatusCode::UNAUTHORIZED,
        ErrorCode::Unauthorized,
        "Admin authentication required".to_owned(),
      ),

      Self::Forbidden => (
        StatusCode::FORBIDDEN,
        ErrorCode::Forbidden,
        "You do not have permission to perform this action".to_owned(),
      ),

      Self::Conflict { message } => (StatusCode::CONFLICT, ErrorCode::Conflict, message),

      Self::Internal { context, source } => {
        tracing::error!(
          error.context = context,
          error.source = %source,
          error.source_debug = ?source,
          "Internal application error"
        );

        (
          StatusCode::INTERNAL_SERVER_ERROR,
          ErrorCode::InternalError,
          "An unexpected error occurred".to_owned(),
        )
      }

      Self::Database(error) => {
        tracing::error!(
          error.kind = %error,
          error.debug = ?error,
          error.chain = %format_error_chain(&error),
          "Database operation failed",
        );

        match error {
          DatabaseError::Timeout { .. } => (
            StatusCode::SERVICE_UNAVAILABLE,
            ErrorCode::DatabaseTimeout,
            "The service is temporarily unavailable".to_owned(),
          ),

          DatabaseError::Connection { .. } | DatabaseError::Unavailable { .. } => (
            StatusCode::SERVICE_UNAVAILABLE,
            ErrorCode::DatabaseUnavailable,
            "The database is temporarily unavailable".to_owned(),
          ),

          DatabaseError::Constraint {
            kind: ConstraintKind::Unique,
            ..
          } => (
            StatusCode::CONFLICT,
            ErrorCode::Conflict,
            "The requested operation conflicts with existing data".to_owned(),
          ),

          DatabaseError::Constraint { .. }
          | DatabaseError::Query { .. }
          | DatabaseError::Domain(_)
          | DatabaseError::InvalidConfiguration => (
            StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::InternalError,
            "An unexpected error occurred".to_owned(),
          ),

          DatabaseError::NoPeriods => (
            StatusCode::BAD_GATEWAY,
            ErrorCode::UpstreamError,
            "An upstream dependency didn't return the expected data".to_owned(),
          ),

          DatabaseError::DateOverrideAlreadyExists => (
            StatusCode::CONFLICT,
            ErrorCode::DateOverrideAlreadyExists,
            "A date override already exists for the specified date.".to_string(),
          ),
        }
      }

      Self::CeitiApi(error) => {
        tracing::error!(
          error.kind = %error,
          error.debug = ?error,
          error.chain = %format_error_chain(&error),
          "CEITI API operation failed"
        );

        match error {
          CeitiError::InvalidJson { .. } => (
            StatusCode::BAD_GATEWAY,
            ErrorCode::UpstreamError,
            "Received an invalid or unreadable response from an upstream dependency".to_owned(),
          ),

          CeitiError::RequestFailed { .. } => (
            StatusCode::BAD_GATEWAY,
            ErrorCode::UpstreamError,
            "Failed to connect to an upstream dependency".to_owned(),
          ),
        }
      }

      Self::ScheduleService(error) => {
        tracing::error!(
          error.kind = %error,
          error.debug = ?error,
          error.chain = %format_error_chain(&error),
          "Schedule service operation failed"
        );

        match error {
          ScheduleServiceError::Database { .. } => (
            StatusCode::BAD_GATEWAY,
            ErrorCode::DatabaseUnavailable,
            "An error occurred while trying to get the default schedule from the database"
              .to_owned(),
          ),

          ScheduleServiceError::Ceiti { .. } => (
            StatusCode::BAD_GATEWAY,
            ErrorCode::UpstreamError,
            "Failed to connect to an upstream dependency".to_owned(),
          ),

          ScheduleServiceError::Domain { .. } => (
            StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::InternalError,
            "An unexpected error occurred".to_owned(),
          ),
        }
      }
      Self::DateOverrideService(DateOverrideServiceError::Database(
        error @ DatabaseError::DateOverrideAlreadyExists,
      )) => Self::Database(error).response_parts(),

      Self::DateOverrideService(error) => {
        tracing::error!(
          error.kind = %error,
          error.debug = ?error,
          error.chain = %format_error_chain(&error),
          "Date override service operation failed"
        );

        match error {
          DateOverrideServiceError::Database { .. } => (
            StatusCode::BAD_GATEWAY,
            ErrorCode::DatabaseUnavailable,
            "An error occurred while trying to work with an override from the database".to_owned(),
          ),

          DateOverrideServiceError::Domain { .. } => (
            StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::InternalError,
            "An unexpected error occurred".to_owned(),
          ),

          DateOverrideServiceError::NotFound(..) => (
            StatusCode::NOT_FOUND,
            ErrorCode::ResourceNotFound,
            error.to_string(),
          ),

          DateOverrideServiceError::EmptyUpdate => (
            StatusCode::BAD_REQUEST,
            ErrorCode::EmptyUpdate,
            error.to_string(),
          ),
        }
      }

      Self::RequestBody(error) => error.response_parts(),
    }
  }
}

// Axum automatically uses this implementation
// when a handler returns an AppError.
impl IntoResponse for AppError {
  fn into_response(self) -> Response {
    let (status, code, message) = self.response_parts();

    let body = ErrorBody {
      code,
      detail: message.clone(),
      message,
    };

    (status, Json(body)).into_response()
  }
}

impl From<DomainError> for AppError {
  fn from(error: DomainError) -> Self {
    Self::internal("Domain operation failed", error)
  }
}

impl From<AdminAuthServiceError> for AppError {
  fn from(value: AdminAuthServiceError) -> Self {
    match value {
      AdminAuthServiceError::Database(source) => source.into(),
      AdminAuthServiceError::Domain(source) => source.into(),
      AdminAuthServiceError::InvalidCredentials => Self::InvalidCredentials,
      AdminAuthServiceError::InvalidToken => Self::Unauthorized,
      AdminAuthServiceError::Cache(source) => Self::Internal {
        context: "Failed to access the admin session cache",
        source,
      },
      AdminAuthServiceError::TokenGeneration(source) => Self::Internal {
        context: "Failed to generate an admin session token",
        source: source.into(),
      },
    }
  }
}

pub struct AppResponse<T> {
  pub status: StatusCode,
  pub headers: HeaderMap,
  pub body: Option<T>,
}

impl<T> AppResponse<T> {
  pub fn new(status: StatusCode, body: T) -> Self {
    Self {
      status,
      headers: HeaderMap::new(),
      body: Some(body),
    }
  }

  pub fn empty(status: StatusCode) -> Self {
    Self {
      status,
      headers: HeaderMap::new(),
      body: None,
    }
  }

  pub fn with_headers(mut self, headers: HeaderMap) -> Self {
    self.headers = headers;
    self
  }

  pub fn map<U>(self, map: impl FnOnce(T) -> U) -> AppResponse<U> {
    AppResponse {
      status: self.status,
      headers: self.headers,
      body: self.body.map(map),
    }
  }

  pub fn with_typed_header<H: axum_extra::headers::Header>(mut self, header: H) -> Self {
    self.headers.typed_insert(header);
    self
  }

  pub fn with_cookie(mut self, cookie: Cookie<'static>) -> Result<Self, AppError> {
    let cookie =
      HeaderValue::from_str(&cookie.to_string()).map_err(|source| AppError::Internal {
        context: "Failed to serialize the cookie into a valid header",
        source: source.into(),
      })?;

    self.headers.append(SET_COOKIE, cookie);

    Ok(self)
  }
}

impl<T: IntoResponse> IntoResponse for AppResponse<T> {
  fn into_response(self) -> Response {
    // The tuple form inserts the headers once; appending them again would
    // duplicate multi-valued headers such as Set-Cookie.
    match self.body {
      Some(body) => (self.status, self.headers, body).into_response(),
      None => (self.status, self.headers).into_response(),
    }
  }
}

// Convenient return type for handlers and services.
pub type AppResult<T> = Result<AppResponse<T>, AppError>;

#[cfg(test)]
mod tests {
  use pretty_assertions::assert_eq;

  use super::*;
  use axum::http::HeaderName;

  #[test]
  fn not_found_maps_to_404() {
    let error = AppError::not_found(NotFoundKind::User, None);

    let (status, code, message) = error.response_parts();

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(code, ErrorCode::UserNotFound);
    assert_eq!(message, "The requested user does not exist");
  }

  #[test]
  fn custom_not_found_message() {
    let error = AppError::not_found(
      NotFoundKind::Resource,
      Some("Project was not found".to_owned()),
    );

    let (_, code, message) = error.response_parts();

    assert_eq!(code, ErrorCode::ResourceNotFound);
    assert_eq!(message, "Project was not found");
  }

  #[tokio::test]
  async fn app_response_builders_preserve_status_headers_and_body() {
    let mut headers = HeaderMap::new();
    headers.insert(
      HeaderName::from_static("x-existing"),
      HeaderValue::from_static("present"),
    );
    headers.insert(
      HeaderName::from_static("x-custom"),
      HeaderValue::from_static("value"),
    );
    let response = AppResponse::new(StatusCode::CREATED, "hello")
      .with_headers(headers)
      .map(|body| format!("{body}!"))
      .into_response();

    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers()["x-existing"], "present");
    assert_eq!(response.headers()["x-custom"], "value");
    let body = axum::body::to_bytes(response.into_body(), 1024)
      .await
      .unwrap();
    assert_eq!(&body[..], b"hello!");

    let empty = AppResponse::<()>::empty(StatusCode::NO_CONTENT).into_response();
    assert_eq!(empty.status(), StatusCode::NO_CONTENT);
    assert!(
      axum::body::to_bytes(empty.into_body(), 1024)
        .await
        .unwrap()
        .is_empty()
    );
  }

  #[test]
  fn internal_error_does_not_expose_source() {
    let error = AppError::internal(
      "Connecting to database",
      std::io::Error::new(
        std::io::ErrorKind::ConnectionRefused,
        "Database connection refused at 10.0.0.5",
      ),
    );

    let (status, code, message) = error.response_parts();

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(code, ErrorCode::InternalError);
    assert_eq!(message, "An unexpected error occurred");
    assert!(!message.contains("10.0.0.5"));
  }

  #[test]
  fn error_chain_joins_nested_sources() {
    #[derive(Debug)]
    struct Leaf;

    impl std::fmt::Display for Leaf {
      fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "leaf failure")
      }
    }

    impl StdError for Leaf {}

    #[derive(Debug)]
    struct Middle {
      source: Leaf,
    }

    impl std::fmt::Display for Middle {
      fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "middle failure")
      }
    }

    impl StdError for Middle {
      fn source(&self) -> Option<&(dyn StdError + 'static)> {
        Some(&self.source)
      }
    }

    assert_eq!(
      format_error_chain(&Middle { source: Leaf }),
      "middle failure -> leaf failure"
    );
  }
}
