use std::net::IpAddr;

use axum_governor::GovernorLayer;

use crate::{
  config::RateLimitPolicy,
  http::middleware::rate_limit::{
    key_extractor::AdminSessionRateLimitKey,
    layer::{build_admin_session_rate_limit_layer, build_rate_limit_layer},
  },
};

mod error;
mod key_extractor;
mod layer;

#[derive(Clone)]
pub struct AdminSessionRateLimitLayer {
  pub ip: GovernorLayer<IpAddr>,
  pub session_id: GovernorLayer<AdminSessionRateLimitKey>,
}

#[derive(Clone)]
pub struct RateLimitLayers {
  pub general: GovernorLayer<IpAddr>,
  pub admin_auth: GovernorLayer<IpAddr>,
  pub admin_session: AdminSessionRateLimitLayer,
  pub expensive: GovernorLayer<IpAddr>,
}

impl RateLimitLayers {
  pub fn new(policy: &RateLimitPolicy, trusted_proxies: &[IpAddr]) -> Self {
    let admin_session = AdminSessionRateLimitLayer {
      ip: build_rate_limit_layer(&policy.admin_session.ip, trusted_proxies),
      session_id: build_admin_session_rate_limit_layer(&policy.admin_session.session_id),
    };

    Self {
      general: build_rate_limit_layer(&policy.general, trusted_proxies),
      admin_auth: build_rate_limit_layer(&policy.admin_auth, trusted_proxies),
      admin_session,
      expensive: build_rate_limit_layer(&policy.expensive, trusted_proxies),
    }
  }
}
