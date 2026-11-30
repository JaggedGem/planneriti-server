use std::net::IpAddr;
use std::num::NonZeroU32;

use axum_governor::{GovernorConfigBuilder, GovernorLayer, Quota};

use crate::config::RateLimit;
use crate::http::middleware::rate_limit::key_extractor::PeerIp;

pub fn build_rate_limit_layer(policy: &RateLimit) -> GovernorLayer<IpAddr> {
  let replenish_secs = u32::try_from(policy.replenish.num_seconds())
    .expect("rate limit replenish interval exceeds u32 seconds");

  assert!(
    policy.replenish.subsec_nanos() == 0,
    "rate limit replenish interval must use whole seconds"
  );

  let replenish =
    NonZeroU32::new(replenish_secs).expect("rate limit replenish interval must not be zero");

  let quota = Quota::seconds_per_request(replenish).burst(policy.burst);

  let config = GovernorConfigBuilder::default()
    .with_extractor(PeerIp::default())
    .expect_connect_info()
    .quota_default(quota)
    .finish()
    .expect("invalid rate limit configuration");

  GovernorLayer::new(config)
}
