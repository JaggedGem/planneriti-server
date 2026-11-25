use std::sync::Arc;

use axum_extra::headers::ETag;
use chrono::NaiveDate;
use moka::future::Cache;

use crate::{
  http::dto::schedule::{ByDateResponse, ScheduleResponse},
  services::schedule::cache::{error::ScheduleCacheResult, etag::generate_etag},
};

pub struct CachedBaseSchedule {
  pub schedule: ByDateResponse,
  pub etag: ETag,
}

#[derive(Clone)]
pub struct ScheduleCache {
  base: Cache<NaiveDate, Arc<CachedBaseSchedule>>,
}

impl Default for ScheduleCache {
  fn default() -> Self {
    Self {
      base: Cache::builder().max_capacity(256).build(),
    }
  }
}

impl ScheduleCache {
  pub fn new() -> Self {
    Self {
      base: Cache::builder().max_capacity(256).build(),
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
}
