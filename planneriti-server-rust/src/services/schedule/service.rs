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
  services::schedule::error::{ScheduleServiceError, ScheduleServiceResult},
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
    let Ok(expiry_ms) = i64::try_from(self.config.schedule_expiry_ms) else {
      return true;
    };
    Utc::now() - last_checked_at >= TimeDelta::milliseconds(expiry_ms)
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

  async fn get_cached_schedule(&self) -> ScheduleServiceResult<Option<Vec<SchedulePeriod>>> {
    let rows = self.db.get_default_schedule().await?;

    if rows.is_empty() {
      return Ok(None);
    }

    let schedule = rows
      .into_iter()
      .map(SchedulePeriod::try_from)
      .collect::<DomainResult<Vec<_>>>()?;

    Ok(Some(schedule))
  }

  pub async fn get_default_schedule(&self) -> ScheduleServiceResult<Vec<SchedulePeriod>> {
    let sync_state = self.db.get_sync_state().await?;

    let schedule: Vec<SchedulePeriod> = match &sync_state {
      Some(row) if !self.is_expired(row.last_checked_at) => self
        .db
        .get_default_schedule()
        .await?
        .into_iter()
        .map(SchedulePeriod::try_from)
        .collect::<DomainResult<Vec<_>>>()?,
      _ => {
        let res = self.ceiti_client.get_default_schedule().await;

        match res {
          Ok(res) => {
            let new_import_id = res.import_id.clone();
            let new_published_at = res.published_at;

            let periods = match mapper::try_into_domain(res) {
              Ok(periods) => periods,
              Err(err) => {
                tracing::warn!(
                  error = ?err,
                  "CEITI API response could not be converted; checking for a cached schedule"
                );

                match self.get_cached_schedule().await? {
                  Some(schedule) => return Ok(schedule),
                  None => return Err(ScheduleServiceError::Domain(err)),
                }
              }
            };
            let should_sync = match &sync_state {
              Some(row) => {
                new_published_at > row.published_at
                  || (new_published_at == row.published_at && new_import_id != row.import_id)
              }
              None => true,
            };

            if should_sync {
              self
                .sync(&new_import_id, &new_published_at, &periods)
                .await?;
            } else {
              self.db.touch_sync_state(Utc::now()).await?;
              return Ok(
                self
                  .db
                  .get_default_schedule()
                  .await?
                  .into_iter()
                  .map(SchedulePeriod::try_from)
                  .collect::<DomainResult<Vec<_>>>()?,
              );
            }

            periods
          }

          Err(err) => {
            tracing::warn!(
              error = ?err,
              "CEITI API request failed; checking for a cached schedule"
            );

            match self.get_cached_schedule().await? {
              Some(schedule) => schedule,
              None => return Err(ScheduleServiceError::Ceiti(err)),
            }
          }
        }
      }
    };

    Ok(schedule)
  }
}
