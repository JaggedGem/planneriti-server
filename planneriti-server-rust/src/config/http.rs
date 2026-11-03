use std::net::IpAddr;

use anyhow::{Result, ensure};
use axum::http::{HeaderValue, uri::Authority};

use super::env::Environment;

#[derive(Clone)]
pub struct HttpConfig {
  pub allowed_hosts: Vec<String>,
  pub allowed_origins: Vec<HeaderValue>,
  pub request_timeout_secs: u64,
  pub max_body_bytes: usize,
}

// Host patterns intentionally exclude ports, userinfo, paths and bare wildcards.
fn valid_host(host: &str) -> bool {
  if host.starts_with('[') && host.ends_with(']') {
    return host[1..host.len() - 1]
      .parse::<std::net::Ipv6Addr>()
      .is_ok();
  }
  host.parse::<IpAddr>().is_ok()
    || (host.len() <= 253
      && host.split('.').all(|label| {
        !label.is_empty()
          && label.len() <= 63
          && !label.starts_with('-')
          && !label.ends_with('-')
          && label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
      }))
}

pub(crate) fn authority_host(authority: &Authority) -> Option<String> {
  let host = authority.host().to_ascii_lowercase();
  if !valid_host(&host)
    || authority.as_str().contains('@')
    || !authority
      .as_str()
      .to_ascii_lowercase()
      .strip_prefix(&host)
      .is_some_and(|tail| {
        tail.is_empty()
          || tail
            .strip_prefix(':')
            .is_some_and(|port| port.parse::<u16>().is_ok())
      })
  {
    return None;
  }
  Some(host)
}

impl HttpConfig {
  pub(super) fn read(env: &Environment<'_>, production: bool) -> Result<Self> {
    let mut allowed_hosts = env.list("ALLOWED_HOSTS")?;
    ensure!(
      !production || !allowed_hosts.is_empty(),
      "ALLOWED_HOSTS is required in production"
    );
    if allowed_hosts.is_empty() {
      allowed_hosts = vec!["localhost".into(), "127.0.0.1".into(), "[::1]".into()];
    }
    for host in &mut allowed_hosts {
      *host = host.to_ascii_lowercase();
      let suffix = host.strip_prefix("*.").unwrap_or(host);
      ensure!(
        valid_host(suffix)
          && (!host.starts_with("*.")
            || suffix.parse::<IpAddr>().is_err() && !suffix.starts_with('[')),
        "ALLOWED_HOSTS must contain DNS names, IP addresses, or *.domain patterns without ports"
      );
    }
    let mut allowed_origins = Vec::new();
    for origin in env.list("CORS_ALLOW_ORIGINS")? {
      let uri: axum::http::Uri = origin
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid CORS_ALLOW_ORIGINS"))?;
      ensure!(
        matches!(uri.scheme_str(), Some("http" | "https"))
          && uri.authority().is_some()
          && uri.authority().and_then(authority_host).is_some()
          && uri.path() == "/"
          && uri.query().is_none()
          && !origin.ends_with('/'),
        "CORS_ALLOW_ORIGINS must contain exact HTTP(S) origins without paths or trailing slashes"
      );
      allowed_origins.push(
        HeaderValue::from_str(&origin)
          .map_err(|_| anyhow::anyhow!("Invalid CORS_ALLOW_ORIGINS"))?,
      );
    }
    let request_timeout_secs = env.parse_or("HTTP_REQUEST_TIMEOUT", 15)?;
    ensure!(
      (1..=25).contains(&request_timeout_secs),
      "HTTP_REQUEST_TIMEOUT must be between 1 and 25 seconds (below the 30-second shutdown deadline)"
    );
    let max_body_bytes = env.parse_or("HTTP_MAX_BODY_BYTES", 1024 * 1024)?;
    ensure!(
      (1..=16 * 1024 * 1024).contains(&max_body_bytes),
      "HTTP_MAX_BODY_BYTES must be between 1 and 16777216 bytes"
    );
    Ok(Self {
      allowed_hosts,
      allowed_origins,
      request_timeout_secs,
      max_body_bytes,
    })
  }
}
