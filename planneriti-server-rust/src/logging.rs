use anyhow::{Context, Result};
use tracing_subscriber::{EnvFilter, fmt};

pub fn init() -> Result<()> {
  let filter =
    EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,tower_http=info"));

  fmt()
    .with_env_filter(filter)
    .with_target(true)
    .try_init()
    .map_err(|err| anyhow::anyhow!("{err}"))
    .context("Failed to initialize tracing subscriber")?;

  Ok(())
}
