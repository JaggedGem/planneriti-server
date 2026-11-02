pub mod config;

use std::path::PathBuf;

use anyhow::{Ok, Result};
use clap::Parser;
use config::Config;

#[derive(Debug, Parser)]
#[command(version, about = "The PlannerITI Server")]
struct Arguments {
  #[arg(long = "env-path", short = 'e')]
  env_path: Option<PathBuf>,
}

fn main() -> Result<()> {
  let args = Arguments::parse();

  let config = Config::load(match &args.env_path {
    Some(val) => Some(val),
    None => None,
  })?;

  Ok(())
}
