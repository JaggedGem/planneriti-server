use std::net::IpAddr;

use axum_governor::GovernorLayer;

use crate::{config::RateLimitPolicy, http::middleware::rate_limit::layer::build_rate_limit_layer};

mod key_extractor;
mod layer;

#[derive(Clone)]
pub struct RateLimitLayers {
  pub general: GovernorLayer<IpAddr>,
  pub admin_auth: GovernorLayer<IpAddr>,
  pub admin_session: GovernorLayer<IpAddr>,
  pub expensive: GovernorLayer<IpAddr>,
}

impl RateLimitLayers {
  pub fn new(policy: &RateLimitPolicy) -> Self {
    Self {
      general: build_rate_limit_layer(&policy.general),
      admin_auth: build_rate_limit_layer(&policy.admin_auth),
      admin_session: build_rate_limit_layer(&policy.admin_session),
      expensive: build_rate_limit_layer(&policy.expensive),
    }
  }
}
