use std::net::IpAddr;

use anyhow::{Result, ensure};
use axum::http::{HeaderValue, uri::Authority};

use super::env::Environment;

#[derive(Debug, Clone)]
pub struct HttpConfig {
  pub allowed_hosts: Vec<String>,
  /// The exact, single frontend origin allowed to make credentialed (cookie)
  /// cross-origin requests and required on browser-facing state-changing
  /// requests. `None` in development falls back to same-origin-only checks.
  pub frontend_origin: Option<HeaderValue>,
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
    let frontend_origin = match env.optional("FRONTEND_ORIGIN")? {
      Some(origin) => {
        let uri: axum::http::Uri = origin
          .parse()
          .map_err(|_| anyhow::anyhow!("Invalid FRONTEND_ORIGIN"))?;
        ensure!(
          matches!(uri.scheme_str(), Some("http" | "https"))
            && uri.authority().is_some()
            && uri.authority().and_then(authority_host).is_some()
            && uri.path() == "/"
            && uri.query().is_none()
            && !origin.ends_with('/'),
          "FRONTEND_ORIGIN must be an exact HTTP(S) origin without paths or trailing slashes"
        );
        Some(
          HeaderValue::from_str(&origin).map_err(|_| anyhow::anyhow!("Invalid FRONTEND_ORIGIN"))?,
        )
      }
      None => {
        ensure!(!production, "FRONTEND_ORIGIN is required in production");
        None
      }
    };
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
      frontend_origin,
      request_timeout_secs,
      max_body_bytes,
    })
  }
}

#[cfg(test)]
mod tests {
  use super::{authority_host, valid_host};
  use axum::http::uri::Authority;
  use pretty_assertions::assert_eq;

  fn authority(value: &str) -> Authority {
    value.parse().unwrap()
  }

  #[test]
  fn accepts_plain_hosts_and_ports_case_insensitively() {
    for (value, expected) in [
      ("example.com", "example.com"),
      ("EXAMPLE.COM", "example.com"),
      ("example.com:8080", "example.com"),
      ("127.0.0.1:3000", "127.0.0.1"),
      ("[::1]", "[::1]"),
      ("[::1]:443", "[::1]"),
    ] {
      assert_eq!(authority_host(&authority(value)).as_deref(), Some(expected));
    }
  }

  #[test]
  fn rejects_userinfo_invalid_ports_and_trailing_authority_data() {
    for value in [
      "user@example.com",
      "user:pass@example.com",
      "example.com:",
      "example.com:invalid",
      "example.com:65536",
      "example.com:443:80",
      "bad_host",
      "example..com",
      "-example.com",
      "example-.com",
    ] {
      let Ok(authority) = value.parse::<Authority>() else {
        continue;
      };
      assert_eq!(authority_host(&authority), None, "{value}");
    }
  }

  #[test]
  fn validates_dns_ip_and_bracketed_ipv6_hosts() {
    for value in [
      "localhost",
      "example.com",
      "a-b.c-d.example",
      "127.0.0.1",
      "[::1]",
      "[2001:db8::1]",
    ] {
      assert!(valid_host(value), "{value}");
    }
    for value in [
      "",
      ".example.com",
      "example..com",
      "example.com.",
      "exa mple.com",
      "-example.com",
      "example-.com",
      "[not-an-ip]",
      "[::1",
    ] {
      assert!(!valid_host(value), "{value}");
    }
  }
}
