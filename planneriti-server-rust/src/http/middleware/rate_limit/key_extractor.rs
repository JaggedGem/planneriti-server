use std::net::{IpAddr, Ipv6Addr, SocketAddr};

use axum::{extract::ConnectInfo, http::request::Parts};
use axum_governor::{ExtractionError, KeyExtractor, KeyOutcome};
use uuid::Uuid;

use crate::{
  domain::admin::session::AdminSession, http::middleware::rate_limit::error::RateLimitError,
};

pub struct ClientIp {
  pub trusted_proxies: Vec<IpAddr>,
}

impl KeyExtractor for ClientIp {
  type Key = IpAddr;

  fn requires_connect_info(&self) -> bool {
    true
  }

  fn extract(&self, parts: &Parts) -> Result<KeyOutcome<IpAddr>, ExtractionError> {
    let peer = parts
      .extensions
      .get::<ConnectInfo<SocketAddr>>()
      .ok_or(ExtractionError::MissingConnectInfo)?
      .0
      .ip()
      .to_canonical();
    let client = if self.trusted_proxies.contains(&peer) {
      // A trusted proxy must replace this header with a single verified address.
      const HEADER: &str = "x-forwarded-for";
      let mut addresses = parts.headers.get_all(HEADER).iter();
      let address = addresses
        .next()
        .ok_or(ExtractionError::MissingHeader(HEADER))?;
      address
        .to_str()
        .ok()
        .filter(|_| addresses.next().is_none())
        .and_then(|address| address.parse::<IpAddr>().ok())
        .ok_or(ExtractionError::MalformedHeader(HEADER))?
        .to_canonical()
    } else {
      peer
    };
    let key = match client {
      IpAddr::V4(_) => client,
      IpAddr::V6(ip) => IpAddr::V6(Ipv6Addr::from_bits(ip.to_bits() & (u128::MAX << 72))),
    };
    Ok(KeyOutcome::new(key))
  }
}

#[derive(Debug, Clone, Copy)]
pub struct AdminSessionRateLimitKeyExtractor;

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub struct AdminSessionRateLimitKey(pub Uuid);

impl KeyExtractor for AdminSessionRateLimitKeyExtractor {
  type Key = AdminSessionRateLimitKey;

  fn extract(&self, parts: &Parts) -> Result<KeyOutcome<Self::Key>, ExtractionError> {
    let session = parts
      .extensions
      .get::<AdminSession>()
      .ok_or_else(|| ExtractionError::Other(Box::new(RateLimitError::MissingAdminSession)))?;

    Ok(KeyOutcome::new(AdminSessionRateLimitKey(session.id.0)))
  }
}

#[cfg(test)]
mod tests {
  use axum::http::Request;
  use chrono::Utc;

  use crate::domain::admin::session::AdminId;

  use super::*;

  #[test]
  fn client_ip_accepts_forwarding_only_from_the_configured_proxy() {
    let proxy = "127.0.0.1".parse::<IpAddr>().unwrap();
    let extractor = ClientIp {
      trusted_proxies: vec![proxy],
    };
    let (mut parts, ()) = Request::new(()).into_parts();
    parts
      .headers
      .insert("x-forwarded-for", "198.51.100.4".parse().unwrap());
    parts
      .extensions
      .insert(ConnectInfo("192.0.2.4:1234".parse::<SocketAddr>().unwrap()));
    assert_eq!(
      extractor.extract(&parts).unwrap().key,
      "192.0.2.4".parse::<IpAddr>().unwrap()
    );

    parts
      .extensions
      .insert(ConnectInfo("127.0.0.1:1234".parse::<SocketAddr>().unwrap()));
    assert_eq!(
      extractor.extract(&parts).unwrap().key,
      "198.51.100.4".parse::<IpAddr>().unwrap()
    );
    parts
      .headers
      .append("x-forwarded-for", "203.0.113.4".parse().unwrap());
    assert!(matches!(
      extractor.extract(&parts),
      Err(ExtractionError::MalformedHeader(_))
    ));
  }

  #[test]
  fn key_requires_a_session_extension_and_uses_its_id() {
    let (mut parts, ()) = Request::new(()).into_parts();
    let extractor = AdminSessionRateLimitKeyExtractor;

    assert!(matches!(
      extractor.extract(&parts),
      Err(ExtractionError::Other(error))
        if matches!(error.downcast_ref::<RateLimitError>(), Some(RateLimitError::MissingAdminSession))
    ));

    let id = Uuid::new_v4();
    let now = Utc::now();
    parts.extensions.insert(AdminSession {
      id: AdminId(id),
      username: "admin".into(),
      token_hash: "test-token-hash".into(),
      created_at: now,
      last_used_at: now,
    });
    assert_eq!(
      extractor.extract(&parts).unwrap().key,
      AdminSessionRateLimitKey(id)
    );
  }
}
