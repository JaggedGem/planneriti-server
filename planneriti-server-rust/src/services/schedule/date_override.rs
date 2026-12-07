use std::collections::HashSet;

use chrono::NaiveDate;

use crate::{
  common::PaginatedResult,
  db::{
    Database,
    repositories::date_override::{ActiveUpdate, DateOverrideRepository},
  },
  domain::{
    error::DomainError,
    schedule::{
      OverrideId,
      date_override::{
        DateOverrideFilters, DateOverrideSorting, NewDateOverride, Pagination, UpdateDateOverride,
        UpdateResult,
      },
      period::DateOverride,
    },
  },
  services::schedule::error::{DateOverrideServiceError, DateOverrideServiceResult},
};

pub struct DateOverrideService {
  db: Database,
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
  pub fn new(db: Database) -> Self {
    Self { db }
  }

  pub async fn create(
    &self,
    new_override: NewDateOverride,
  ) -> DateOverrideServiceResult<DateOverride> {
    Ok(self.db.create(new_override).await?)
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
      UpdateResult::Updated(value) | UpdateResult::Unchanged(value) => value,

      UpdateResult::NotFound => return Err(DateOverrideServiceError::NotFound(id)),
    };

    Ok(result)
  }

  pub async fn delete(&self, id: OverrideId) -> DateOverrideServiceResult<bool> {
    Ok(self.db.delete(id).await?.is_some())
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
    let deleted_ids: HashSet<_> = deleted.into_iter().map(|(id, _)| id).collect();
    let affected = u32::try_from(deleted_ids.len())
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;
    let not_found_ids = ids
      .into_iter()
      .filter(|id| !deleted_ids.contains(id))
      .collect();

    Ok(BulkDeleteResult {
      requested,
      affected,
      not_found_ids,
    })
  }

  pub async fn bulk_update_active(
    &self,
    updates: &[ActiveUpdate],
    updated_by: Option<&str>,
  ) -> DateOverrideServiceResult<BulkUpdateActiveResult> {
    let mut seen = HashSet::new();
    let ids: Vec<_> = updates
      .iter()
      .map(|update| update.id)
      .filter(|id| seen.insert(*id))
      .collect();
    let requested =
      u32::try_from(ids.len()).map_err(|source| DomainError::InvalidNumberConversion { source })?;

    let matched = self.db.bulk_update_active(updates, updated_by).await?;
    let matched_ids: HashSet<_> = matched.iter().map(|row| row.id).collect();
    let changed = matched
      .iter()
      .filter(|row| row.changed_date.is_some())
      .count();
    let affected =
      u32::try_from(changed).map_err(|source| DomainError::InvalidNumberConversion { source })?;
    let unchanged = u32::try_from(matched_ids.len() - changed)
      .map_err(|source| DomainError::InvalidNumberConversion { source })?;
    let not_found_ids = ids
      .into_iter()
      .filter(|id| !matched_ids.contains(id))
      .collect();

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
    Ok(
      self
        .db
        .find_active_between(start_date, end_date, false)
        .await?,
    )
  }
}
