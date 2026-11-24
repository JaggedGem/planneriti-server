use std::sync::Arc;

use chrono::NaiveDate;
use moka::future::Cache;

use crate::domain::schedule::period::EffectiveScheduleDay;

pub struct CachedBaseSchedule {
  pub schedule: EffectiveScheduleDay,
  pub etag: String,
}

pub struct ScheduleCache {
  base: Cache<NaiveDate, Arc<CachedBaseSchedule>>,
}

impl ScheduleCache {}
