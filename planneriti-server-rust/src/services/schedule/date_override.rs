use std::collections::HashSet;

use chrono::NaiveDate;

use crate::{
  common::PaginatedResult,
  db::{
    Database,
    repositories::schedule::{ActiveUpdate, DateOverrideRepository},
  },
  domain::{
    error::DomainError,
    schedule::{
      OverrideId,
      date_override::{
        DateOverrideFilters, DateOverrideSortField, DateOverrideSorting, NewDateOverride,
        Pagination, SortDirection, UpdateDateOverride, UpdateResult,
      },
      period::DateOverride,
    },
  },
  services::schedule::{
    cache::ScheduleCache,
    error::{DateOverrideServiceError, DateOverrideServiceResult},
  },
};

pub struct DateOverrideService {
  db: Database,
  cache: ScheduleCache,
}

pub struct BulkDeleteResult {
  pub requested: u32,
  pub affected: u32,
  pub not_found_ids: Vec<OverrideId>,
}

pub struct BulkUpdateActiveResult {
  pub requested: u32,
  pub affected: u32,
  pub unchanged: u32,
  pub not_found_ids: Vec<OverrideId>,
}

impl DateOverrideService {
  pub fn new(db: Database, cache: ScheduleCache) -> Self {
    Self { db, cache }
  }

  pub async fn create(
    &self,
    new_override: NewDateOverride,
  ) -> DateOverrideServiceResult<DateOverride> {
    let result = self.db.create(new_override).await?;

    self.cache.invalidate_base(result.date).await;

    Ok(result)
  }

  pub async fn get(&self, id: OverrideId) -> DateOverrideServiceResult<Option<DateOverride>> {
    Ok(self.db.find_by_id(id).await?)
  }

  pub async fn list(
    &self,
    filters: DateOverrideFilters,
    pagination: Pagination,
    sorting: DateOverrideSorting,
  ) -> DateOverrideServiceResult<PaginatedResult<DateOverride>> {
    Ok(self.db.list(&filters, &pagination, &sorting).await?)
  }

  pub async fn update(
    &self,
    id: OverrideId,
    updated_by: String,
    update: UpdateDateOverride,
  ) -> DateOverrideServiceResult<DateOverride> {
    if update.is_empty() {
      return Err(DateOverrideServiceError::EmptyUpdate);
    }

    let result = match self.db.update(id, updated_by, update).await? {
      UpdateResult::Updated(value) => {
        self.cache.invalidate_base(value.date).await;

        value
      }

      UpdateResult::Unchanged(value) => value,

      UpdateResult::NotFound => return Err(DateOverrideServiceError::NotFound(id)),
    };

    Ok(result)
  }

  pub async fn delete(&self, id: OverrideId) -> DateOverrideServiceResult<bool> {
    let Some(date) = self.db.delete(id).await? else {
      return Ok(false);
    };

    self.cache.invalidate_base(date).await;

    Ok(true)
  }

  pub async fn bulk_delete(
    &self,
    ids: &[OverrideId],
  ) -> DateOverrideServiceResult<BulkDeleteResult> {
    let mut seen = HashSet::new();
    let ids: Vec<_> = ids.iter().copied().filter(|id| seen.insert(*id)).collect();
    let requested =
      u32::try_from(ids.len()).map_err(|source| DomainError::InvalidNumberConversion { source })?;

    let deleted = self.db.bulk_delete(&ids).await?;
    let (deleted_ids, dates): (HashSet<_>, Vec<_>) = deleted.into_iter().unzip();
    let affected = u32::try_from(dates.len())
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;
    let not_found_ids = ids
      .into_iter()
      .filter(|id| !deleted_ids.contains(id))
      .collect();

    self.invalidate_dates(dates).await;

    Ok(BulkDeleteResult {
      requested,
      affected,
      not_found_ids,
    })
  }

  pub async fn bulk_update_active(
    &self,
    updates: &[ActiveUpdate],
  ) -> DateOverrideServiceResult<BulkUpdateActiveResult> {
    let mut seen = HashSet::new();
    let ids: Vec<_> = updates
      .iter()
      .map(|update| update.id)
      .filter(|id| seen.insert(*id))
      .collect();
    let requested =
      u32::try_from(ids.len()).map_err(|source| DomainError::InvalidNumberConversion { source })?;

    let matched = self.db.bulk_update_active(updates).await?;
    let matched_ids: HashSet<_> = matched.iter().map(|row| row.id).collect();
    let dates: Vec<_> = matched
      .into_iter()
      .filter_map(|row| row.changed_date)
      .collect();
    let affected = u32::try_from(dates.len())
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;
    let unchanged = u32::try_from(matched_ids.len() - dates.len())
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;
    let not_found_ids = ids
      .into_iter()
      .filter(|id| !matched_ids.contains(id))
      .collect();

    self.invalidate_dates(dates).await;

    Ok(BulkUpdateActiveResult {
      requested,
      affected,
      unchanged,
      not_found_ids,
    })
  }

  pub async fn get_for_date(
    &self,
    date: NaiveDate,
  ) -> DateOverrideServiceResult<Option<DateOverride>> {
    Ok(self.db.find_by_date(date).await?)
  }

  pub async fn get_for_date_range(
    &self,
    start_date: NaiveDate,
    end_date: NaiveDate,
  ) -> DateOverrideServiceResult<Vec<DateOverride>> {
    if start_date > end_date {
      return Ok(Vec::new());
    }

    let filters = DateOverrideFilters {
      start_date: Some(start_date),
      end_date: Some(end_date),
      is_active: Some(true),
      search: None,
    };
    let sorting = DateOverrideSorting {
      field: DateOverrideSortField::Date,
      direction: SortDirection::Asc,
    };
    let per_page = Pagination::MAX_PER_PAGE;
    let mut page = 1;
    let mut overrides = Vec::new();
    let mut total = None;

    loop {
      let result = self
        .list(
          filters.clone(),
          Pagination::new(Some(page), Some(per_page)),
          sorting,
        )
        .await?;
      let expected_total = *total.get_or_insert(result.total);
      let page_is_empty = result.items.is_empty();
      overrides.extend(result.items);

      let found = u64::try_from(overrides.len())
        .map_err(|error| DomainError::InvalidNumberConversion { source: error })?;
      if found >= expected_total || page_is_empty {
        break;
      }

      page = page.checked_add(1).ok_or(DomainError::InvalidTotalNumber)?;
    }

    Ok(overrides)
  }

  async fn invalidate_dates(&self, mut dates: Vec<NaiveDate>) {
    dates.sort_unstable();
    dates.dedup();

    for date in dates {
      self.cache.invalidate_base(date).await;
    }
  }
}
