use reqwest::Error;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CeitiError {
  #[error("The JSON returned was unable to be deserialized")]
  InvalidJson {
    #[source]
    error: Option<Error>,
  },

  #[error("The request to the API failed")]
  RequestFailed {
    #[source]
    error: Option<Error>,
  },
}

pub type CeitiResult<T> = Result<T, CeitiError>;

#[cfg(test)]
mod tests {
  use pretty_assertions::assert_eq;

  use super::*;

  #[test]
  fn messages_are_stable_and_sources_are_optional() {
    let invalid_json = CeitiError::InvalidJson { error: None };
    assert_eq!(
      invalid_json.to_string(),
      "The JSON returned was unable to be deserialized"
    );

    let request_failed = CeitiError::RequestFailed { error: None };
    assert_eq!(request_failed.to_string(), "The request to the API failed");
  }
}
