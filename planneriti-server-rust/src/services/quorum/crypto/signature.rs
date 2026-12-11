use ed25519_dalek::{Signature, VerifyingKey};

use crate::{
  domain::quorum::{contributor::ContributorPublicKey, crypto::ContributorSignature},
  services::quorum::crypto::error::{CryptoError, CryptoResult},
};

pub fn verify_signature(
  public_key: &ContributorPublicKey,
  message: &[u8],
  signature: &ContributorSignature,
) -> CryptoResult<()> {
  let key = VerifyingKey::from_bytes(&public_key.0)
    .map_err(|source| CryptoError::InvalidPublicKey { source })?;

  if key.is_weak() {
    return Err(CryptoError::WeakPublicKey);
  }

  let signature = Signature::from_bytes(&signature.0);

  key
    .verify_strict(message, &signature)
    .map_err(|source| CryptoError::InvalidSignature { source })
}
