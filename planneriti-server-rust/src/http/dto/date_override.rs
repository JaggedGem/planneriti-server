use chrono::NaiveDate;
use serde::{Deserialize, Deserializer, Serialize};

use crate::domain::schedule::{
  OverrideId, PeriodId,
  date_override::{DateOverrideSortField, DateOverrideSorting, SortDirection},
  period::{DateOverride, OverrideMode, OverrideSource, SchedulePeriod},
};

#[derive(Debug, Deserialize)]
pub struct DateOverrideListFiltersQuery {
  pub start_date: Option<NaiveDate>,
  pub end_date: Option<NaiveDate>,
  pub is_active: Option<bool>,
  pub search: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct DateOverrideListPaginationQuery {
  pub page: Option<u32>,
  pub page_size: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct DateOverrideListQuery {
  pub filters: Option<DateOverrideListFiltersQuery>,
  pub pagination: Option<DateOverrideListPaginationQuery>,
  pub sorting: Option<DateOverrideSorting>,
}

#[derive(Debug, Deserialize)]
pub struct DateOverrideListGetQuery {
  pub start_date: Option<NaiveDate>,
  pub end_date: Option<NaiveDate>,
  pub is_active: Option<bool>,
  pub search: Option<String>,
  pub page: Option<u32>,
  pub page_size: Option<u32>,
  #[serde(default)]
  pub field: DateOverrideSortField,
  #[serde(default)]
  pub direction: SortDirection,
}

#[derive(Debug, Serialize)]
pub struct DateOverrideResponse {
  pub id: OverrideId,
  pub date: NaiveDate,
  pub mode: OverrideMode,
  pub reason: String,
  pub is_active: bool,
  pub source: OverrideSource,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub replace_weekday: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub recover_from_date: Option<NaiveDate>,

  pub periods: Vec<SchedulePeriod>,
  pub removals: Vec<PeriodId>,
}

impl From<DateOverride> for DateOverrideResponse {
  fn from(value: DateOverride) -> Self {
    Self {
      id: value.id,
      date: value.date,
      mode: value.mode,
      reason: value.reason,
      is_active: value.is_active,
      source: value.source,
      replace_weekday: value.replace_weekday,
      recover_from_date: value.recover_from_date,
      periods: value.periods,
      removals: value.removals,
    }
  }
}

#[derive(Debug, Serialize)]
pub struct DateOverrideListResponse {
  pub items: Vec<DateOverrideResponse>,
  pub total: u64,
  pub page: u32,
  pub page_size: u32,
}

#[derive(Debug, Deserialize)]
pub struct CreateDateOverrideRequest {
  pub date: NaiveDate,
  pub mode: OverrideMode,
  pub reason: String,
  pub replace_weekday: Option<String>,
  pub recover_from_date: Option<NaiveDate>,
  pub is_active: bool,
  pub source: OverrideSource,

  pub periods: Vec<SchedulePeriod>,
  pub removals: Vec<PeriodId>,
}

#[derive(Debug, Serialize)]
pub struct CreateDateOverrideResponse(pub DateOverrideResponse);

#[derive(Debug, Deserialize)]
pub struct UpdateDateOverrideRequest {
  pub mode: Option<OverrideMode>,
  pub reason: Option<String>,
  #[serde(default, deserialize_with = "present_nullable")]
  pub replace_weekday: Option<Option<String>>,
  #[serde(default, deserialize_with = "present_nullable")]
  pub recover_from_date: Option<Option<NaiveDate>>,
  pub is_active: Option<bool>,
  pub source: Option<OverrideSource>,

  pub periods: Option<Vec<SchedulePeriod>>,
  pub removals: Option<Vec<PeriodId>>,
}

// Preserve JSON null so a PATCH can clear a nullable column.
fn present_nullable<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
  D: Deserializer<'de>,
  T: Deserialize<'de>,
{
  Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Serialize)]
pub struct UpdateDateOverrideResponse(pub DateOverrideResponse);

#[derive(Debug, Deserialize)]
pub struct BulkDeleteDateOverridesRequest {
  pub ids: Vec<OverrideId>,
}

#[derive(Debug, Serialize)]
pub struct BulkDeleteDateOverridesResponse {
  pub requested: u32,
  pub affected: u32,
  pub not_found_ids: Vec<OverrideId>,
}

#[derive(Debug, Deserialize)]
pub struct BulkSetDateOverrideStatusRequest {
  pub overrides: Vec<DateOverrideStatusUpdate>,
}

#[derive(Debug, Deserialize)]
pub struct DateOverrideStatusUpdate {
  pub id: OverrideId,
  pub status: bool,
}

#[derive(Debug, Serialize)]
pub struct BulkSetDateOverrideStatusResponse {
  pub requested: u32,
  pub affected: u32,
  pub unchanged: u32,
  pub not_found_ids: Vec<OverrideId>,
}
