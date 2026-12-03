use axum::{Json, extract::State};
use reqwest::StatusCode;

use crate::{
  domain::schedule::date_override::{DateOverrideFilters, Pagination},
  error::{AppResponse, AppResult},
  http::{
    ScheduleState,
    dto::date_override::{DateOverrideListQuery, DateOverrideListResponse, DateOverrideResponse},
  },
};

pub async fn list(
  State(schedule): State<ScheduleState>,
  Json(body): Json<DateOverrideListQuery>,
) -> AppResult<Json<DateOverrideListResponse>> {
  let filters = match body.filters {
    Some(filters) => DateOverrideFilters {
      start_date: filters.start_date,
      end_date: filters.end_date,
      is_active: filters.is_active,
      search: filters.search,
    },
    None => DateOverrideFilters::default(),
  };

  let pagination = match body.pagination {
    Some(pagination) => Pagination::new(pagination.page, pagination.page_size),
    None => Pagination::default(),
  };

  let result = schedule
    .overrides
    .list(filters, pagination, body.sorting.unwrap_or_default())
    .await?;

  let data = DateOverrideListResponse {
    items: result
      .items
      .into_iter()
      .map(|override_| DateOverrideResponse {
        id: override_.id,
        date: override_.date,
        mode: override_.mode,
        reason: override_.reason,
        is_active: override_.is_active,
        source: override_.source,
        periods: override_.periods,
        removals: override_.removals,
      })
      .collect(),
    page: result.page,
    total: result.total,
    page_size: result.per_page,
  };

  let response = AppResponse::new(StatusCode::OK, Json(data));

  Ok(response)
}
