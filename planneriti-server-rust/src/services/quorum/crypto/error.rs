use thiserror::Error;

#[derive(Debug, Error)]
pub enum CryptoError {
  #[error("The provided public key bytes could not be parsed")]
  InvalidPublicKey {
    source: ed25519_dalek::ed25519::Error,
  },

  #[error("The provided public key is too weak")]
  WeakPublicKey,

  #[error("The provided signature could not be verified")]
  InvalidSignature {
    source: ed25519_dalek::ed25519::Error,
  },
}

pub type CryptoResult<T> = Result<T, CryptoError>;
