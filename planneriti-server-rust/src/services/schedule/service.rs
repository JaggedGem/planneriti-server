use chrono::{DateTime, TimeDelta, Utc};

use crate::{
  config::Config,
  db::{
    Database, models::schedule::ScheduleSyncStateRow,
    repositories::schedule_repository::ScheduleRepository,
  },
  domain::error::DomainResult,
  domain::schedule::period::SchedulePeriod,
  integrations::ceiti::{CeitiClient, mapper},
  services::schedule::error::ScheduleServiceResult,
};

pub struct ScheduleService {
  ceiti_client: CeitiClient,
  db: Database,
  config: Config,
}

impl ScheduleService {
  pub fn new(ceiti_client: CeitiClient, db: Database, config: Config) -> Self {
    Self {
      ceiti_client,
      db,
      config,
    }
  }

  fn is_expired(&self, last_checked_at: DateTime<Utc>) -> bool {
    let expiry_ms = i64::try_from(self.config.schedule_expiry_ms).unwrap_or(i64::MAX);
    Utc::now() - last_checked_at >= TimeDelta::milliseconds(expiry_ms)
  }

  fn should_sync(&self, old_import_id: &str, new_import_id: &str) -> bool {
    old_import_id != new_import_id
  }

  async fn sync(
    &self,
    import_id: &str,
    published_at: &DateTime<Utc>,
    periods: &[SchedulePeriod],
  ) -> ScheduleServiceResult<()> {
    self
      .db
      .update_default_schedule(
        &ScheduleSyncStateRow {
          import_id: import_id.to_owned(),
          published_at: *published_at,
          last_checked_at: Utc::now(),
        },
        periods,
      )
      .await?;

    Ok(())
  }

  pub async fn get_default_schedule(&self) -> ScheduleServiceResult<Vec<SchedulePeriod>> {
    let sync_state = self.db.get_sync_state().await?;

    let schedule: Vec<SchedulePeriod> = match &sync_state {
      Some(row) if !self.is_expired(row.last_checked_at) => {
        let res = self.db.get_default_schedule().await?;
        res
          .into_iter()
          .map(SchedulePeriod::try_from)
          .collect::<DomainResult<Vec<_>>>()?
      }
      _ => {
        let res = self.ceiti_client.get_default_schedule().await?;

        let new_import_id = res.import_id.clone();
        let new_published_at = res.published_at;

        let periods = mapper::try_into_domain(res)?;

        if self.should_sync(
          match &sync_state {
            Some(val) => &val.import_id,
            None => "",
          },
          &new_import_id,
        ) {
          self
            .sync(&new_import_id, &new_published_at, &periods)
            .await?;
        } else {
          self.db.touch_sync_state(Utc::now()).await?;
        }

        periods
      }
    };

    Ok(schedule)
  }
}
