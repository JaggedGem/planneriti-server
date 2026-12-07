use std::{sync::Arc, time::Duration};

use chrono::Utc;
use tokio::task::JoinHandle;

use crate::db::{
  Database,
  repositories::admin_session::{AdminSessionRepository, SessionPolicy},
};

pub fn spawn_cleanup_task(
  database: Arc<Database>,
  policy: SessionPolicy,
  retry_interval: Duration,
) -> JoinHandle<()> {
  tokio::spawn(async move {
    loop {
      // Calculate the next UTC midnight.
      let now = Utc::now();

      let next_midnight = now
        .date_naive()
        .succ_opt()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|datetime| datetime.and_utc());

      let delay: Duration = match next_midnight {
        Some(midnight) => (midnight - now).to_std().unwrap_or(Duration::ZERO),

        None => {
          tracing::error!("Failed to calculate next cleanup time");
          Duration::from_secs(24 * 60 * 60)
        }
      };

      tokio::time::sleep(delay).await;

      // Retry failed cleanups at the configured interval.
      loop {
        match database.delete_expired(&policy).await {
          Ok(()) => {
            tracing::debug!("Expired admin sessions cleaned up");
            break;
          }

          Err(error) => {
            tracing::error!(
                %error,
                retry_in_secs = retry_interval.as_secs(),
                "Failed to clean up expired admin sessions"
            );

            tokio::time::sleep(retry_interval).await;
          }
        }
      }
    }
  })
}
