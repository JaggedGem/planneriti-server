use axum::{
  Extension, Json,
  extract::{Query, State},
};
use reqwest::StatusCode;

use crate::{
  db::models::schedule::NewDateOverride,
  domain::{
    admin::session::AdminSession,
    schedule::date_override::{DateOverrideFilters, DateOverrideSorting, Pagination},
  },
  error::{AppResponse, AppResult},
  http::{
    ScheduleState,
    dto::date_override::{
      CreateDateOverrideRequest, CreateDateOverrideResponse, DateOverrideListGetQuery,
      DateOverrideListQuery, DateOverrideListResponse, DateOverrideResponse,
    },
  },
};

pub async fn query_list(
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

  list_overrides(
    schedule,
    filters,
    pagination,
    body.sorting.unwrap_or_default(),
  )
  .await
}

pub async fn list(
  State(schedule): State<ScheduleState>,
  Query(params): Query<DateOverrideListGetQuery>,
) -> AppResult<Json<DateOverrideListResponse>> {
  let filters = DateOverrideFilters {
    start_date: params.start_date,
    end_date: params.end_date,
    is_active: params.is_active,
    search: params.search,
  };

  let pagination = Pagination::new(params.page, params.page_size);

  let sorting = DateOverrideSorting {
    field: params.field,
    direction: params.direction,
  };

  list_overrides(schedule, filters, pagination, sorting).await
}

async fn list_overrides(
  schedule: ScheduleState,
  filters: DateOverrideFilters,
  pagination: Pagination,
  sorting: DateOverrideSorting,
) -> AppResult<Json<DateOverrideListResponse>> {
  let result = schedule
    .overrides
    .list(filters, pagination, sorting)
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

pub async fn create(
  State(schedule): State<ScheduleState>,
  Extension(session): Extension<AdminSession>,
  Json(body): Json<CreateDateOverrideRequest>,
) -> AppResult<Json<CreateDateOverrideResponse>> {
  let updated_by = Some(session.username);
  let new_override = NewDateOverride {
    date: body.date,
    mode: body.mode,
    reason: body.reason,
    replace_weekday: body.replace_weekday,
    recover_from_date: body.recover_from_date,
    is_active: body.is_active,
    source: body.source,
    updated_by,
    periods: body.periods,
    removals: body.removals,
  };

  let result = schedule.overrides.create(new_override).await?;

  let body = DateOverrideResponse {
    id: result.id,
    date: result.date,
    mode: result.mode,
    reason: result.reason,
    is_active: result.is_active,
    source: result.source,
    periods: result.periods,
    removals: result.removals,
  };

  let response = AppResponse::new(StatusCode::OK, Json(CreateDateOverrideResponse(body)));

  Ok(response)
}
