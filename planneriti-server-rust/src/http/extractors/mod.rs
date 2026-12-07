use axum::{
  Json,
  extract::{
    Path, Query,
    rejection::{JsonRejection, PathRejection, QueryRejection},
  },
  http::StatusCode,
};
use axum_extra::extract::WithRejection;

use crate::error::{AppError, RequestBodyError};

pub type AppJson<T> = WithRejection<Json<T>, AppError>;
pub type AppPath<T> = WithRejection<Path<T>, AppError>;
pub type AppQuery<T> = WithRejection<Query<T>, AppError>;

impl From<JsonRejection> for AppError {
  fn from(rejection: JsonRejection) -> Self {
    let error = match rejection {
      JsonRejection::JsonDataError(_) => RequestBodyError::InvalidStructure,
      JsonRejection::JsonSyntaxError(_) => RequestBodyError::InvalidJson,
      JsonRejection::MissingJsonContentType(_) => RequestBodyError::UnsupportedMediaType,
      JsonRejection::BytesRejection(error) if error.status() == StatusCode::PAYLOAD_TOO_LARGE => {
        return Self::PayloadTooLarge;
      }
      _ => RequestBodyError::Unreadable,
    };

    error.into()
  }
}

impl From<PathRejection> for AppError {
  fn from(rejection: PathRejection) -> Self {
    if rejection.status().is_server_error() {
      Self::internal("Failed to extract request path parameters", rejection)
    } else {
      Self::bad_request("The request contains invalid path parameters")
    }
  }
}

impl From<QueryRejection> for AppError {
  fn from(_: QueryRejection) -> Self {
    Self::bad_request("The request contains invalid query parameters")
  }
}
