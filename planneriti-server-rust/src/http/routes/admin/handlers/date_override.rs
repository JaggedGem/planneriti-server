use axum::{
  Extension, Json,
  extract::{Path, Query, State},
  http::StatusCode,
};
use axum_extra::extract::WithRejection;

use crate::{
  db::{
    models::schedule::{NewDateOverride, UpdateDateOverride},
    repositories::schedule::ActiveUpdate,
  },
  domain::{
    admin::session::AdminSession,
    schedule::{
      OverrideId,
      date_override::{DateOverrideFilters, DateOverrideSorting, Pagination},
    },
  },
  error::{AppError, AppResponse, AppResult, NotFoundKind},
  http::{
    ScheduleState,
    dto::date_override::{
      BulkDeleteDateOverridesRequest, BulkDeleteDateOverridesResponse,
      BulkSetDateOverrideStatusRequest, BulkSetDateOverrideStatusResponse,
      CreateDateOverrideRequest, CreateDateOverrideResponse, DateOverrideListGetQuery,
      DateOverrideListQuery, DateOverrideListResponse, DateOverrideResponse,
      UpdateDateOverrideRequest, UpdateDateOverrideResponse,
    },
    extractors::{AppJson, AppPath, AppQuery},
  },
};

pub async fn query_list(
  State(schedule): State<ScheduleState>,
  WithRejection(Json(body), _): AppJson<DateOverrideListQuery>,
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
  WithRejection(Query(params), _): AppQuery<DateOverrideListGetQuery>,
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
      .map(DateOverrideResponse::from)
      .collect(),
    page: result.page,
    total: result.total,
    page_size: result.per_page,
  };

  Ok(AppResponse::new(StatusCode::OK, Json(data)))
}

pub async fn create(
  State(schedule): State<ScheduleState>,
  Extension(session): Extension<AdminSession>,
  WithRejection(Json(body), _): AppJson<CreateDateOverrideRequest>,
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

  Ok(AppResponse::new(
    StatusCode::CREATED,
    Json(CreateDateOverrideResponse(result.into())),
  ))
}

pub async fn get_override(
  State(schedule): State<ScheduleState>,
  WithRejection(Path(id), _): AppPath<OverrideId>,
) -> AppResult<Json<DateOverrideResponse>> {
  let result = schedule.overrides.get(id).await?;

  let Some(result) = result else {
    return Err(AppError::NotFound {
      kind: NotFoundKind::Resource,
      message: Some("The requested override was not found".to_string()),
    });
  };

  Ok(AppResponse::new(StatusCode::OK, Json(result.into())))
}

pub async fn update(
  State(schedule): State<ScheduleState>,
  Extension(session): Extension<AdminSession>,
  WithRejection(Path(id), _): AppPath<OverrideId>,
  WithRejection(Json(body), _): AppJson<UpdateDateOverrideRequest>,
) -> AppResult<Json<UpdateDateOverrideResponse>> {
  let updated_by = session.username;

  let UpdateDateOverrideRequest {
    is_active,
    mode,
    reason,
    recover_from_date,
    replace_weekday,
    source,
    periods,
    removals,
  } = body;

  let update = UpdateDateOverride {
    is_active: is_active.into(),
    mode: mode.into(),
    periods: periods.into(),
    reason: reason.into(),
    replace_weekday: replace_weekday.into(),
    recover_from_date: recover_from_date.into(),
    source: source.into(),
    removals: removals.into(),
  };

  let result = schedule.overrides.update(id, updated_by, update).await?;

  Ok(AppResponse::new(
    StatusCode::OK,
    Json(UpdateDateOverrideResponse(result.into())),
  ))
}

pub async fn delete(
  State(schedule): State<ScheduleState>,
  WithRejection(Path(id), _): AppPath<OverrideId>,
) -> AppResult<()> {
  match schedule.overrides.delete(id).await? {
    true => Ok(AppResponse::empty(StatusCode::NO_CONTENT)),
    false => Err(AppError::NotFound {
      kind: NotFoundKind::Resource,
      message: Some("The requested date override was not found".to_string()),
    }),
  }
}

pub async fn bulk_delete(
  State(schedule): State<ScheduleState>,
  WithRejection(Json(body), _): AppJson<BulkDeleteDateOverridesRequest>,
) -> AppResult<Json<BulkDeleteDateOverridesResponse>> {
  let result = schedule.overrides.bulk_delete(&body.ids).await?;
  let response = BulkDeleteDateOverridesResponse {
    requested: result.requested,
    affected: result.affected,
    not_found_ids: result.not_found_ids,
  };

  Ok(AppResponse::new(StatusCode::OK, Json(response)))
}

pub async fn bulk_status(
  State(schedule): State<ScheduleState>,
  WithRejection(Json(body), _): AppJson<BulkSetDateOverrideStatusRequest>,
) -> AppResult<Json<BulkSetDateOverrideStatusResponse>> {
  let overrides: Vec<ActiveUpdate> = body
    .overrides
    .into_iter()
    .map(|update| ActiveUpdate {
      id: update.id,
      is_active: update.status,
    })
    .collect();

  let result = schedule.overrides.bulk_update_active(&overrides).await?;
  let response = BulkSetDateOverrideStatusResponse {
    requested: result.requested,
    affected: result.affected,
    unchanged: result.unchanged,
    not_found_ids: result.not_found_ids,
  };

  Ok(AppResponse::new(StatusCode::OK, Json(response)))
}
