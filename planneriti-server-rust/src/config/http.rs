use std::{net::IpAddr, num::NonZeroU32};

use anyhow::{Result, ensure};
use axum::http::{HeaderValue, uri::Authority};
use chrono::Duration;
use serde::Deserialize;

use super::{
  common::{deserialize_duration, duration_or},
  env::Environment,
  file::HttpSettings,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RateLimit {
  pub burst: NonZeroU32,
  #[serde(deserialize_with = "deserialize_duration")]
  pub replenish: Duration,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdminSessionRateLimit {
  pub ip: RateLimit,
  pub session_id: RateLimit,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RateLimitPolicy {
  pub general: RateLimit,
  pub admin_auth: RateLimit,
  pub admin_session: AdminSessionRateLimit,
  pub expensive: RateLimit,
}

#[derive(Debug, Clone)]
pub struct HttpConfig {
  pub allowed_hosts: Vec<String>,
  pub trusted_proxy_ips: Vec<IpAddr>,
  /// The exact, single frontend origin allowed to make credentialed (cookie)
  /// cross-origin requests and required on browser-facing state-changing
  /// requests. `None` in development falls back to same-origin-only checks.
  pub frontend_origin: Option<HeaderValue>,
  pub request_timeout_secs: u64,
  pub max_body_bytes: usize,
  pub rate_limits: RateLimitPolicy,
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
  let host = authority.host();
  if !valid_host(host)
    || authority.as_str().contains('@')
    || !authority.as_str().strip_prefix(host).is_some_and(|tail| {
      tail.is_empty()
        || tail
          .strip_prefix(':')
          .is_some_and(|port| port.parse::<u16>().is_ok())
    })
  {
    return None;
  }
  Some(host.to_ascii_lowercase())
}

impl RateLimit {
  fn with_environment(self, env: &Environment<'_>, tier: &str, key: &str) -> Result<Self> {
    let burst_name = format!("RATE_LIMIT_{tier}_BURST");
    let burst = NonZeroU32::new(env.parse_or(&burst_name, self.burst.get())?)
      .ok_or_else(|| anyhow::anyhow!("{burst_name} must be positive"))?;
    ensure!(
      burst.get() <= 100_000,
      "http.rate_limits.{key}.burst ({burst_name}) cannot exceed 100000"
    );
    let interval_name = format!("RATE_LIMIT_{tier}_REPLENISH");
    let replenish = duration_or(env, &interval_name, self.replenish)?;
    ensure!(
      (1..=86_400).contains(&replenish.num_seconds()) && replenish.subsec_nanos() == 0,
      "http.rate_limits.{key}.replenish ({interval_name}) must be a positive whole number of seconds, up to one day"
    );
    Ok(Self { burst, replenish })
  }
}

impl RateLimitPolicy {
  fn with_environment(self, env: &Environment<'_>) -> Result<Self> {
    Ok(Self {
      general: self.general.with_environment(env, "GENERAL", "general")?,
      admin_auth: self
        .admin_auth
        .with_environment(env, "ADMIN_AUTH", "admin_auth")?,
      admin_session: AdminSessionRateLimit {
        ip: self
          .admin_session
          .ip
          .with_environment(env, "ADMIN_SESSION_IP", "admin_session.ip")?,
        session_id: self.admin_session.session_id.with_environment(
          env,
          "ADMIN_SESSION_ID",
          "admin_session.session_id",
        )?,
      },
      expensive: self
        .expensive
        .with_environment(env, "EXPENSIVE", "expensive")?,
    })
  }
}

impl HttpConfig {
  pub(super) fn read(
    env: &Environment<'_>,
    production: bool,
    settings: HttpSettings,
  ) -> Result<Self> {
    let mut allowed_hosts = env.list_or("ALLOWED_HOSTS", settings.allowed_hosts)?;
    ensure!(
      !production || !allowed_hosts.is_empty(),
      "http.allowed_hosts (ALLOWED_HOSTS) is required in production"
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
        "http.allowed_hosts (ALLOWED_HOSTS) must contain DNS names, IP addresses, or *.domain patterns without ports"
      );
    }
    let trusted_proxy_ips = env
      .list_or("TRUSTED_PROXY_IPS", settings.trusted_proxy_ips)?
      .into_iter()
      .map(|ip| {
        ip.parse::<IpAddr>()
          .map(|ip| ip.to_canonical())
          .map_err(|_| {
            anyhow::anyhow!("http.trusted_proxy_ips (TRUSTED_PROXY_IPS) must contain IP addresses")
          })
      })
      .collect::<Result<Vec<_>>>()?;
    let frontend_origin = match env
      .optional("FRONTEND_ORIGIN")?
      .or(settings.frontend_origin)
      .filter(|origin| !origin.is_empty())
    {
      Some(origin) => {
        let uri: axum::http::Uri = origin
          .parse()
          .map_err(|_| anyhow::anyhow!("Invalid http.frontend_origin (FRONTEND_ORIGIN)"))?;
        ensure!(
          matches!(uri.scheme_str(), Some("http" | "https"))
            && uri.authority().is_some()
            && uri.authority().and_then(authority_host).is_some()
            && uri.path() == "/"
            && uri.query().is_none()
            && !origin.ends_with('/')
            && !origin.contains('#'),
          "http.frontend_origin (FRONTEND_ORIGIN) must be an exact HTTP(S) origin without paths or trailing slashes"
        );
        ensure!(
          !production || uri.scheme_str() == Some("https"),
          "http.frontend_origin (FRONTEND_ORIGIN) must use HTTPS in production"
        );
        Some(
          HeaderValue::from_str(&origin)
            .map_err(|_| anyhow::anyhow!("Invalid http.frontend_origin (FRONTEND_ORIGIN)"))?,
        )
      }
      None => {
        ensure!(
          !production,
          "http.frontend_origin (FRONTEND_ORIGIN) is required in production"
        );
        None
      }
    };
    let request_timeout_secs =
      env.parse_or("HTTP_REQUEST_TIMEOUT", settings.request_timeout_secs)?;
    ensure!(
      (1..=25).contains(&request_timeout_secs),
      "http.request_timeout_secs (HTTP_REQUEST_TIMEOUT) must be between 1 and 25 seconds (below the 30-second shutdown deadline)"
    );
    let max_body_bytes = env.parse_or("HTTP_MAX_BODY_BYTES", settings.max_body_bytes)?;
    ensure!(
      (1..=16 * 1024 * 1024).contains(&max_body_bytes),
      "http.max_body_bytes (HTTP_MAX_BODY_BYTES) must be between 1 and 16777216 bytes"
    );
    let rate_limits = settings.rate_limits.with_environment(env)?;
    Ok(Self {
      allowed_hosts,
      trusted_proxy_ips,
      frontend_origin,
      request_timeout_secs,
      max_body_bytes,
      rate_limits,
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
