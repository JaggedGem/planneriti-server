use crate::domain::quorum::{challenge::ChallengeNonce, contributor::ContributorPublicKey};

pub const REGISTRATION_DOMAIN: &[u8] = b"planneriti:quorum:registration:v1\0";

pub fn registration_message(nonce: &ChallengeNonce, public_key: &ContributorPublicKey) -> Vec<u8> {
  let mut message = Vec::with_capacity(64);

  message.extend_from_slice(REGISTRATION_DOMAIN);
  message.extend_from_slice(nonce.as_bytes());
  message.extend_from_slice(&public_key.0);

  message
}
