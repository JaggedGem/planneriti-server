use std::sync::Arc;

use axum_extra::headers::ETag;
use chrono::NaiveDate;
use moka::future::Cache;
use tokio::sync::RwLock;

use crate::{
  domain::schedule::period::{SchedulePeriod, ScheduleSyncState},
  http::dto::schedule::{ByDateResponse, ScheduleResponse},
  services::schedule::cache::{error::ScheduleCacheResult, etag::generate_etag},
};

pub struct CachedBaseSchedule {
  pub schedule: ByDateResponse,
  pub etag: ETag,
}

pub struct CachedDefaultSchedule {
  pub schedule: Vec<SchedulePeriod>,
  pub sync_state: ScheduleSyncState,
  pub etag: ETag,
}

pub struct CachedDate {
  pub response: ByDateResponse,
  pub etag: Option<ETag>,
}

#[derive(Clone)]
pub struct ScheduleCache {
  base: Cache<NaiveDate, Arc<CachedBaseSchedule>>,
  default: Arc<RwLock<Option<Arc<CachedDefaultSchedule>>>>,
}

impl Default for ScheduleCache {
  fn default() -> Self {
    Self {
      base: Cache::builder().max_capacity(256).build(),
      default: Arc::new(RwLock::new(None)),
    }
  }
}

impl ScheduleCache {
  pub fn new() -> Self {
    Self {
      base: Cache::builder().max_capacity(256).build(),
      default: Arc::new(RwLock::new(None)),
    }
  }

  pub async fn get_base(&self, date: NaiveDate) -> Option<Arc<CachedBaseSchedule>> {
    self.base.get(&date).await
  }

  pub async fn insert_base(
    &self,
    date: NaiveDate,
    schedule: ByDateResponse,
  ) -> ScheduleCacheResult<ETag> {
    let etag = generate_etag(&ScheduleResponse::Date(schedule.clone()))?;

    self
      .base
      .insert(
        date,
        Arc::new(CachedBaseSchedule {
          schedule,
          etag: etag.clone(),
        }),
      )
      .await;

    Ok(etag)
  }

  pub async fn invalidate_base(&self, date: NaiveDate) {
    self.base.invalidate(&date).await;
  }

  pub async fn get_default(&self) -> Option<Arc<CachedDefaultSchedule>> {
    self.default.read().await.clone()
  }

  pub async fn insert_default(
    &self,
    mut schedule: Vec<SchedulePeriod>,
    sync_state: ScheduleSyncState,
  ) -> ScheduleCacheResult<ETag> {
    schedule.sort_by_key(|a| a.id.0);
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
  use chrono::{Datelike, NaiveDate, NaiveTime, Utc};
  use pretty_assertions::{assert_eq, assert_ne};

  use super::*;
  use crate::{
    domain::schedule::period::{SchedulePeriod, ScheduleSyncState},
    http::dto::schedule::ByDateResponse,
    services::schedule::cache::etag::generate_etag,
  };

  fn date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 3, 18).unwrap()
  }

  fn response(periods: Vec<SchedulePeriod>) -> ByDateResponse {
    ByDateResponse {
      date: date(),
      weekday: date().weekday(),
      periods,
      r#override: None,
    }
  }

  fn period(start_hour: u32, end_hour: u32) -> SchedulePeriod {
    SchedulePeriod::new(
      0,
      NaiveTime::from_hms_opt(start_hour, 0, 0).unwrap(),
      NaiveTime::from_hms_opt(end_hour, 0, 0).unwrap(),
    )
    .unwrap()
  }

  #[tokio::test]
  async fn caches_and_invalidates_schedules_per_date() {
    let cache = ScheduleCache::new();
    assert!(cache.get_base(date()).await.is_none());

    let first = response(vec![period(8, 9)]);
    let etag = cache.insert_base(date(), first.clone()).await.unwrap();
    assert_eq!(
      etag,
      generate_etag(&ScheduleResponse::Date(first.clone())).unwrap()
    );

    let cached = cache.get_base(date()).await.unwrap();
    assert_eq!(cached.schedule.date, first.date);
    assert_eq!(cached.schedule.periods.len(), 1);
    assert_eq!(
      cached.schedule.periods[0].start_time,
      first.periods[0].start_time
    );
    assert_eq!(cached.etag, etag);

    let replacement = response(vec![period(10, 11), period(12, 13)]);
    let replacement_etag = cache
      .insert_base(date(), replacement.clone())
      .await
      .unwrap();
    assert_ne!(replacement_etag, etag);
    let cached = cache.get_base(date()).await.unwrap();
    assert_eq!(cached.schedule.periods.len(), 2);
    assert_eq!(cached.etag, replacement_etag);

    cache.invalidate_base(date()).await;
    assert!(cache.get_base(date()).await.is_none());
  }

  #[tokio::test]
  async fn default_cache_is_empty_and_dates_are_independent() {
    let cache = ScheduleCache::default();
    let other = NaiveDate::from_ymd_opt(2026, 3, 19).unwrap();
    cache
      .insert_base(other, response(vec![period(8, 9)]))
      .await
      .unwrap();

    assert!(cache.get_base(date()).await.is_none());
    assert!(cache.get_base(other).await.is_some());

    cache.invalidate_base(date()).await;
    assert!(cache.get_base(other).await.is_some());
  }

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
