use thiserror::Error;

/// Failure while producing a cache artifact (currently an ETag).
///
/// This lives in `common` and intentionally does not depend on the domain: it is
/// shared by every cache that needs to derive an ETag from a serializable value.
#[derive(Debug, Error)]
pub enum CacheError {
  #[error("The value could not be serialized for ETag generation")]
  Serialization(#[source] serde_json::Error),

  #[error("The generated ETag is invalid")]
  InvalidEtag,
}

pub type CacheResult<T> = Result<T, CacheError>;

#[cfg(test)]
mod tests {
  use std::error::Error as _;

  use pretty_assertions::assert_eq;

  use super::*;

  #[test]
  fn serialization_failures_expose_their_source() {
    let error = CacheError::Serialization(serde_json::Error::io(std::io::Error::other("io")));

    assert_eq!(
      error.to_string(),
      "The value could not be serialized for ETag generation"
    );
    assert!(error.source().is_some());
  }

  #[test]
  fn invalid_etags_have_no_source() {
    let error = CacheError::InvalidEtag;

    assert_eq!(error.to_string(), "The generated ETag is invalid");
    assert!(error.source().is_none());
  }
}
