use std::sync::Arc;

use axum_extra::headers::ETag;
use tokio::sync::RwLock;

use crate::{
  common::{CacheResult, generate_etag},
  domain::schedule::period::{SchedulePeriod, ScheduleSyncState},
};

use super::service::ScheduleResult;

pub struct CachedDefaultSchedule {
  pub schedule: Vec<SchedulePeriod>,
  pub sync_state: ScheduleSyncState,
  pub etag: ETag,
}

impl CachedDefaultSchedule {
  pub fn result(&self) -> ScheduleResult<Vec<SchedulePeriod>> {
    ScheduleResult {
      data: self.schedule.clone(),
      etag: Some(self.etag.clone()),
    }
  }
}

#[derive(Clone, Default)]
pub struct ScheduleCache {
  default: Arc<RwLock<Option<Arc<CachedDefaultSchedule>>>>,
}

impl ScheduleCache {
  pub fn new() -> Self {
    Self::default()
  }

  pub async fn get_default(&self) -> Option<Arc<CachedDefaultSchedule>> {
    self.default.read().await.clone()
  }

  pub async fn insert_default(
    &self,
    mut schedule: Vec<SchedulePeriod>,
    sync_state: ScheduleSyncState,
  ) -> CacheResult<ETag> {
    schedule.sort_unstable_by_key(|period| period.id.0);
    let etag = generate_etag(&schedule)?;

    *self.default.write().await = Some(Arc::new(CachedDefaultSchedule {
      schedule,
      etag: etag.clone(),
      sync_state,
    }));

    Ok(etag)
  }

  pub async fn invalidate_default(&self) {
    *self.default.write().await = None;
  }
}

#[cfg(test)]
mod tests {
  use chrono::{NaiveTime, Utc};
  use pretty_assertions::assert_eq;

  use super::*;

  fn timed_period(id: u16, start_hour: u32, end_hour: u32) -> SchedulePeriod {
    SchedulePeriod::new(
      id,
      NaiveTime::from_hms_opt(start_hour, 0, 0).unwrap(),
      NaiveTime::from_hms_opt(end_hour, 0, 0).unwrap(),
    )
    .unwrap()
  }

  fn sync_state(import_id: &str) -> ScheduleSyncState {
    let now = Utc::now();
    ScheduleSyncState {
      import_id: import_id.into(),
      published_at: now,
      last_checked_at: now,
    }
  }

  #[tokio::test]
  async fn default_cache_sorts_periods_and_invalidates() {
    let cache = ScheduleCache::new();
    assert!(cache.get_default().await.is_none());

    let unsorted = vec![
      timed_period(2, 10, 11),
      timed_period(0, 8, 9),
      timed_period(1, 9, 10),
    ];
    let etag = cache
      .insert_default(unsorted, sync_state("first"))
      .await
      .unwrap();

    let cached = cache.get_default().await.unwrap();
    assert_eq!(
      cached
        .schedule
        .iter()
        .map(|period| period.id.0)
        .collect::<Vec<_>>(),
      [0, 1, 2]
    );
    assert_eq!(cached.sync_state.import_id, "first");
    assert_eq!(cached.etag, etag);
    assert_eq!(etag, generate_etag(&cached.schedule).unwrap());

    let replacement = cache
      .insert_default(vec![timed_period(0, 12, 13)], sync_state("second"))
      .await
      .unwrap();
    assert_ne!(replacement, etag);
    let cached = cache.get_default().await.unwrap();
    assert_eq!(cached.schedule.len(), 1);
    assert_eq!(cached.sync_state.import_id, "second");
    assert_eq!(cached.etag, replacement);

    cache.invalidate_default().await;
    assert!(cache.get_default().await.is_none());
  }
}
