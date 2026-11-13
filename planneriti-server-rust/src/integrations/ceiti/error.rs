use reqwest::Error;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CeitiError {
  #[error("The JSON returned was unable to be deserialized")]
  InvalidJson { error: Option<Error> },

  #[error("The request to the API failed")]
  RequestFailed { error: Option<Error> },
}

pub type CeitiResult<T> = Result<T, CeitiError>;
