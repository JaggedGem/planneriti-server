use std::net::IpAddr;
use std::num::NonZeroU32;

use axum_governor::{GovernorConfigBuilder, GovernorLayer, Quota};

use crate::config::RateLimit;
use crate::http::middleware::rate_limit::key_extractor::{
  AdminSessionRateLimitKey, AdminSessionRateLimitKeyExtractor, ClientIp,
};

fn build_quota(policy: &RateLimit) -> Quota {
  let replenish_secs = u32::try_from(policy.replenish.num_seconds())
    .expect("rate limit replenish interval exceeds u32 seconds");

  assert!(
    policy.replenish.subsec_nanos() == 0,
    "rate limit replenish interval must use whole seconds"
  );

  let replenish =
    NonZeroU32::new(replenish_secs).expect("rate limit replenish interval must not be zero");

  Quota::seconds_per_request(replenish).burst(policy.burst)
}

pub fn build_rate_limit_layer(
  policy: &RateLimit,
  trusted_proxies: &[IpAddr],
) -> GovernorLayer<IpAddr> {
  let quota = build_quota(policy);

  let config = GovernorConfigBuilder::default()
    .with_extractor(ClientIp {
      trusted_proxies: trusted_proxies.to_vec(),
    })
    .expect_connect_info()
    .quota_default(quota)
    .finish()
    .expect("invalid rate limit configuration");

  GovernorLayer::new(config)
}

pub fn build_admin_session_rate_limit_layer(
  policy: &RateLimit,
) -> GovernorLayer<AdminSessionRateLimitKey> {
  let quota = build_quota(policy);

  let config = GovernorConfigBuilder::default()
    .with_extractor(AdminSessionRateLimitKeyExtractor)
    .quota_default(quota)
    .finish()
    .expect("invalid rate limit configuration");

  GovernorLayer::new(config)
}
