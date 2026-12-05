use std::collections::HashMap;

use chrono::{NaiveDate, Utc};
use sqlx::{PgConnection, Postgres, QueryBuilder, query_as};

use crate::{
  common::PaginatedResult,
  db::{
    Database, DatabaseError, DatabaseResult,
    models::schedule::{
      DateOverrideListRow, DateOverridePeriodsRow, DateOverrideRemovedPeriodsRow, DateOverrideRow,
    },
  },
  domain::{
    error::DomainError,
    schedule::{
      OverrideId, PeriodId,
      date_override::{
        DateOverrideFilters, DateOverrideSortField, DateOverrideSorting, NewDateOverride,
        Pagination, SortDirection, UpdateDateOverride, UpdateResult, UpdateValue,
        UpdatedDateOverrideField,
      },
      period::{DateOverride, SchedulePeriod},
    },
  },
};

pub struct ActiveUpdate {
  pub id: OverrideId,
  pub is_active: bool,
}

pub struct ActiveUpdateResult {
  pub id: OverrideId,
  pub changed_date: Option<NaiveDate>,
}

pub trait DateOverrideRepository {
  fn find_by_id(
    &self,
    id: OverrideId,
  ) -> impl Future<Output = DatabaseResult<Option<DateOverride>>> + Send;

  fn list(
    &self,
    filters: &DateOverrideFilters,
    pagination: &Pagination,
    sorting: &DateOverrideSorting,
  ) -> impl Future<Output = DatabaseResult<PaginatedResult<DateOverride>>> + Send;

  fn find_by_date(
    &self,
    date: NaiveDate,
  ) -> impl Future<Output = DatabaseResult<Option<DateOverride>>> + Send;

  fn find_active_between(
    &self,
    start: NaiveDate,
    end: NaiveDate,
    include_recovery_sources: bool,
  ) -> impl Future<Output = DatabaseResult<Vec<DateOverride>>> + Send;

  fn create(
    &self,
    override_: NewDateOverride,
  ) -> impl Future<Output = DatabaseResult<DateOverride>>;

  fn update(
    &self,
    id: OverrideId,
    updated_by: String,
    update: UpdateDateOverride,
  ) -> impl Future<Output = DatabaseResult<UpdateResult<DateOverride>>>;

  fn delete(&self, id: OverrideId) -> impl Future<Output = DatabaseResult<Option<NaiveDate>>>;

  fn bulk_delete(
    &self,
    ids: &[OverrideId],
  ) -> impl Future<Output = DatabaseResult<Vec<(OverrideId, NaiveDate)>>>;

  fn bulk_update_active(
    &self,
    updates: &[ActiveUpdate],
    updated_by: Option<&str>,
  ) -> impl Future<Output = DatabaseResult<Vec<ActiveUpdateResult>>>;
}

#[derive(Default)]
struct OverrideDetails {
  periods: Vec<SchedulePeriod>,
  removals: Vec<PeriodId>,
}

async fn load_override_details(
  connection: &mut PgConnection,
  override_ids: &[i64],
) -> DatabaseResult<HashMap<i64, OverrideDetails>> {
  let mut details = HashMap::new();

  if override_ids.is_empty() {
    return Ok(details);
  }

  let period_rows: Vec<DateOverridePeriodsRow> = sqlx::query_as(
    r#"
    SELECT override_id, period_index, start_time, end_time
    FROM date_override_periods
    WHERE override_id = ANY($1)
    ORDER BY override_id ASC, period_index ASC
    "#,
  )
  .bind(override_ids)
  .fetch_all(&mut *connection)
  .await?;

  for row in period_rows {
    let period_index =
      u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?;
    let period = SchedulePeriod::new(period_index, row.start_time, row.end_time)?;
    details
      .entry(row.override_id)
      .or_default()
      .periods
      .push(period);
  }

  let removal_rows: Vec<DateOverrideRemovedPeriodsRow> = sqlx::query_as(
    r#"
    SELECT override_id, period_index
    FROM date_override_removed_periods
    WHERE override_id = ANY($1)
    ORDER BY override_id ASC, period_index ASC
    "#,
  )
  .bind(override_ids)
  .fetch_all(&mut *connection)
  .await?;

  for row in removal_rows {
    let period_index =
      u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?;
    details
      .entry(row.override_id)
      .or_default()
      .removals
      .push(PeriodId::new(period_index));
  }

  Ok(details)
}

fn build_date_override(
  row: DateOverrideRow,
  details: OverrideDetails,
) -> DatabaseResult<DateOverride> {
  Ok(
    DateOverride::new(
      row.id,
      row.date,
      row.mode,
      row.reason,
      row.is_active,
      row.source,
    )?
    .with_recovery_source(row.replace_weekday, row.recover_from_date)
    .with_periods(details.periods, details.removals),
  )
}

async fn build_date_overrides(
  connection: &mut PgConnection,
  rows: Vec<DateOverrideRow>,
) -> DatabaseResult<Vec<DateOverride>> {
  let override_ids = rows.iter().map(|row| row.id).collect::<Vec<_>>();
  let mut details = load_override_details(connection, &override_ids).await?;

  rows
    .into_iter()
    .map(|row| {
      let row_details = details.remove(&row.id).unwrap_or_default();
      build_date_override(row, row_details)
    })
    .collect()
}

fn apply_filters(query: &mut QueryBuilder<Postgres>, filters: &DateOverrideFilters) {
  if let Some(start_date) = filters.start_date {
    query.push(" AND date >= ").push_bind(start_date);
  }

  if let Some(end_date) = filters.end_date {
    query.push(" AND date <= ").push_bind(end_date);
  }

  if let Some(is_active) = filters.is_active {
    query.push(" AND is_active = ").push_bind(is_active);
  }

  if let Some(search) = filters.search.as_deref() {
    query
      .push(" AND reason ILIKE ")
      .push_bind(format!("%{search}%"));
  }
}

fn add_update<T>(
  query: &mut sqlx::query_builder::Separated<'_, sqlx::Postgres, &str>,
  column: &str,
  value: T,
) where
  T: 'static + sqlx::Encode<'static, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send,
{
  query
    .push(format!(" {column} = "))
    .push_bind_unseparated(value);
}

fn same_periods(current: &[SchedulePeriod], updated: &[SchedulePeriod]) -> bool {
  current.len() == updated.len()
    && current.iter().zip(updated).all(|(current, updated)| {
      current.id.0 == updated.id.0
        && current.start_time == updated.start_time
        && current.end_time == updated.end_time
    })
}

fn same_removals(current: &[PeriodId], updated: &[PeriodId]) -> bool {
  current.len() == updated.len()
    && current
      .iter()
      .zip(updated)
      .all(|(current, updated)| current.0 == updated.0)
}

impl DateOverrideRepository for Database {
  async fn find_by_id(&self, id: OverrideId) -> DatabaseResult<Option<DateOverride>> {
    let mut tx = self.0.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
      .execute(&mut *tx)
      .await?;
    let row: Option<DateOverrideRow> = sqlx::query_as(
      r#"
        SELECT id, date, mode, reason, replace_weekday, recover_from_date,
               is_active, source, updated_by, created_at, updated_at
        FROM date_overrides
        WHERE id = $1
      "#,
    )
    .bind(id.0)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(row) = row else {
      tx.commit().await?;
      return Ok(None);
    };

    let mut details = load_override_details(&mut tx, &[row.id]).await?;
    let row_details = details.remove(&row.id).unwrap_or_default();
    let result = build_date_override(row, row_details)?;
    tx.commit().await?;
    Ok(Some(result))
  }

  async fn list(
    &self,
    filters: &DateOverrideFilters,
    pagination: &Pagination,
    sorting: &DateOverrideSorting,
  ) -> DatabaseResult<PaginatedResult<DateOverride>> {
    let mut tx = self.0.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
      .execute(&mut *tx)
      .await?;
    let mut query = QueryBuilder::<Postgres>::new(
      r#"
        SELECT id, date, mode, reason, replace_weekday, recover_from_date,
               is_active, source, updated_by, created_at, updated_at,
               COUNT(*) OVER() AS total
        FROM date_overrides
        WHERE TRUE
        "#,
    );

    apply_filters(&mut query, filters);

    let sort_field = match sorting.field {
      DateOverrideSortField::CreatedAt => "created_at",
      DateOverrideSortField::IsActive => "is_active",
      DateOverrideSortField::Reason => "reason",
      DateOverrideSortField::UpdatedAt => "updated_at",
      DateOverrideSortField::Date => "date",
    };

    let sort_direction = match sorting.direction {
      SortDirection::Asc => "ASC",
      SortDirection::Desc => "DESC",
    };

    query.push(format!(" ORDER BY {sort_field} {sort_direction}, id ASC"));

    query
      .push(" OFFSET ")
      .push_bind(pagination.offset())
      .push(" LIMIT ")
      .push_bind(pagination.limit());

    let rows = query
      .build_query_as::<DateOverrideListRow>()
      .fetch_all(&mut *tx)
      .await?;

    let total = match rows.first() {
      Some(row) => u64::try_from(row.total).map_err(|_| DomainError::InvalidTotalNumber)?,
      None => {
        let mut query =
          QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM date_overrides WHERE TRUE");

        apply_filters(&mut query, filters);

        let count = query
          .build_query_scalar::<i64>()
          .fetch_one(&mut *tx)
          .await?;

        u64::try_from(count).map_err(|_| DomainError::InvalidTotalNumber)?
      }
    };

    let rows = rows.into_iter().map(|row| row.date_override).collect();
    let overrides = build_date_overrides(&mut tx, rows).await?;
    tx.commit().await?;

    Ok(PaginatedResult {
      total,
      items: overrides,
      page: pagination.page,
      per_page: pagination.per_page,
    })
  }

  async fn find_by_date(&self, date: NaiveDate) -> DatabaseResult<Option<DateOverride>> {
    Ok(self.find_active_between(date, date, false).await?.pop())
  }

  async fn find_active_between(
    &self,
    start: NaiveDate,
    end: NaiveDate,
    include_recovery_sources: bool,
  ) -> DatabaseResult<Vec<DateOverride>> {
    let mut tx = self.0.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
      .execute(&mut *tx)
      .await?;
    // Bound work on recovery chains, including cyclic links in legacy data.
    let rows = sqlx::query_as::<_, DateOverrideRow>(
      "WITH RECURSIVE recovery(date, depth) AS (
         SELECT date, 0 FROM date_overrides WHERE date BETWEEN $1 AND $2 AND is_active
         UNION
         SELECT o.recover_from_date, r.depth + 1
         FROM date_overrides AS o JOIN recovery AS r USING (date)
         WHERE $3 AND r.depth < 31 AND o.is_active
           AND o.mode <> 'empty' AND o.recover_from_date IS NOT NULL
       ), dates AS (SELECT DISTINCT date FROM recovery)
       SELECT o.id, o.date, o.mode, o.reason, o.replace_weekday, o.recover_from_date,
              o.is_active, o.source, o.updated_by, o.created_at, o.updated_at
       FROM date_overrides AS o JOIN dates AS d USING (date)
       WHERE o.is_active ORDER BY o.date",
    )
    .bind(start)
    .bind(end)
    .bind(include_recovery_sources)
    .fetch_all(&mut *tx)
    .await?;
    let overrides = build_date_overrides(&mut tx, rows).await?;
    tx.commit().await?;
    Ok(overrides)
  }

  async fn create(&self, override_: NewDateOverride) -> DatabaseResult<DateOverride> {
    let NewDateOverride {
      date,
      mode,
      reason,
      replace_weekday,
      recover_from_date,
      is_active,
      source,
      updated_by,
      mut periods,
      mut removals,
    } = override_;

    if recover_from_date == Some(date) {
      return Err(DomainError::SelfReferentialRecovery.into());
    }
    periods.sort_unstable_by_key(|period| period.id.0);
    removals.sort_unstable_by_key(|id| id.0);

    let mut tx = self.0.begin().await?;

    let id = sqlx::query_scalar::<_, i64>(
      r#"
      INSERT INTO date_overrides (
        date, mode, reason, replace_weekday, recover_from_date,
        is_active, source, updated_by
      ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
       ON CONFLICT (date) DO NOTHING
       RETURNING id
      "#,
    )
    .bind(date)
    .bind(mode.to_string())
    .bind(&reason)
    .bind(&replace_weekday)
    .bind(recover_from_date)
    .bind(is_active)
    .bind(source.to_string())
    .bind(updated_by)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(id) = id else {
      tx.rollback().await?;

      return Err(DatabaseError::DateOverrideAlreadyExists);
    };

    if !periods.is_empty() {
      let mut query = QueryBuilder::<Postgres>::new(
        r#"
      INSERT INTO date_override_periods (
        override_id, period_index, start_time, end_time
      )
      "#,
      );

      query.push_values(&periods, |mut row, period| {
        row
          .push_bind(id)
          .push_bind(i32::from(period.id.0))
          .push_bind(period.start_time)
          .push_bind(period.end_time);
      });

      query.build().execute(&mut *tx).await?;
    }

    if !removals.is_empty() {
      let mut query = QueryBuilder::<Postgres>::new(
        r#"
      INSERT INTO date_override_removed_periods (
        override_id, period_index
      )
      "#,
      );

      query.push_values(&removals, |mut row, period_id| {
        row.push_bind(id).push_bind(i32::from(period_id.0));
      });

      query.build().execute(&mut *tx).await?;
    }

    tx.commit().await?;

    Ok(DateOverride {
      id: OverrideId::new(id),
      date,
      mode,
      reason,
      is_active,
      source,
      replace_weekday,
      recover_from_date,
      periods,
      removals,
    })
  }

  async fn update(
    &self,
    id: OverrideId,
    updated_by: String,
    mut update: UpdateDateOverride,
  ) -> DatabaseResult<UpdateResult<DateOverride>> {
    // Collections are stored and read in period-index order.
    if let UpdateValue::Update(periods) = &mut update.periods {
      periods.sort_unstable_by_key(|period| period.id.0);
    }
    if let UpdateValue::Update(removals) = &mut update.removals {
      removals.sort_unstable_by_key(|period_id| period_id.0);
    }

    let mut tx = self.0.begin().await?;

    let override_: Option<DateOverrideRow> = query_as(
      r#"
    SELECT id, date, mode, reason, replace_weekday, recover_from_date,
            is_active, source, updated_by, created_at, updated_at
    FROM date_overrides
    WHERE id = $1
    FOR UPDATE
    "#,
    )
    .bind(id.0)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(override_row) = override_ else {
      tx.rollback().await?;

      return Ok(UpdateResult::NotFound);
    };

    let override_ = DateOverride::new(
      override_row.id,
      override_row.date,
      override_row.mode.clone(),
      override_row.reason.clone(),
      override_row.is_active,
      override_row.source.clone(),
    )?;

    let period_rows: Vec<DateOverridePeriodsRow> = query_as(
      r#"
      SELECT override_id, period_index, start_time, end_time
      FROM date_override_periods
      WHERE override_id = $1
      ORDER BY period_index ASC
      FOR UPDATE
      "#,
    )
    .bind(override_row.id)
    .fetch_all(&mut *tx)
    .await?;

    let periods = period_rows
      .into_iter()
      .map(|row| -> DatabaseResult<SchedulePeriod> {
        Ok(SchedulePeriod::new(
          u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?,
          row.start_time,
          row.end_time,
        )?)
      })
      .collect::<DatabaseResult<Vec<_>>>()?;

    let removal_rows: Vec<DateOverrideRemovedPeriodsRow> = query_as(
      r#"
      SELECT override_id, period_index
      FROM date_override_removed_periods
      WHERE override_id = $1
      ORDER BY period_index ASC
      FOR UPDATE
      "#,
    )
    .bind(override_row.id)
    .fetch_all(&mut *tx)
    .await?;

    let removals = removal_rows
      .into_iter()
      .map(|row| -> DatabaseResult<PeriodId> {
        Ok(PeriodId::new(
          u16::try_from(row.period_index).map_err(|_| DomainError::InvalidPeriodNumber)?,
        ))
      })
      .collect::<DatabaseResult<Vec<_>>>()?;

    let override_ = override_
      .with_recovery_source(
        override_row.replace_weekday.clone(),
        override_row.recover_from_date,
      )
      .with_periods(periods, removals);

    let mut query = QueryBuilder::<Postgres>::new(
      r#"
      UPDATE date_overrides
      SET
      "#,
    );

    let mut separated = query.separated(",");
    let mut has_changes = false;

    for update in update.updated_fields() {
      match update {
        UpdatedDateOverrideField::Mode(val) => {
          if override_.mode.to_string() != val.to_string() {
            add_update(&mut separated, "mode", val.to_string());
            has_changes = true;
          }
        }

        UpdatedDateOverrideField::Reason(val) => {
          if override_.reason.as_str() != val.as_str() {
            add_update(&mut separated, "reason", val.clone());
            has_changes = true;
          }
        }

        UpdatedDateOverrideField::ReplaceWeekday(val) => {
          if &override_row.replace_weekday != val {
            add_update(&mut separated, "replace_weekday", val.clone());
            has_changes = true;
          }
        }

        UpdatedDateOverrideField::RecoverFromDate(val) => {
          if *val == Some(override_row.date) {
            return Err(DomainError::SelfReferentialRecovery.into());
          }
          if override_row.recover_from_date != *val {
            add_update(&mut separated, "recover_from_date", *val);
            has_changes = true;
          }
        }

        UpdatedDateOverrideField::IsActive(val) => {
          if override_.is_active != *val {
            add_update(&mut separated, "is_active", *val);
            has_changes = true;
          }
        }

        UpdatedDateOverrideField::Source(val) => {
          if override_.source.to_string() != val.to_string() {
            add_update(&mut separated, "source", val.to_string());
            has_changes = true;
          }
        }

        UpdatedDateOverrideField::Periods(periods) => {
          if same_periods(&override_.periods, periods) {
            continue;
          }

          sqlx::query("DELETE FROM date_override_periods WHERE override_id = $1")
            .bind(id.0)
            .execute(&mut *tx)
            .await?;

          if !periods.is_empty() {
            let mut query = QueryBuilder::<Postgres>::new(
              r#"
              INSERT INTO date_override_periods (
                override_id, period_index, start_time, end_time
              )
              "#,
            );

            query.push_values(periods.iter(), |mut row, period| {
              row
                .push_bind(id.0)
                .push_bind(i32::from(period.id.0))
                .push_bind(period.start_time)
                .push_bind(period.end_time);
            });

            query.build().execute(&mut *tx).await?;
          }

          has_changes = true;
        }

        UpdatedDateOverrideField::Removals(removals) => {
          if same_removals(&override_.removals, removals) {
            continue;
          }

          sqlx::query("DELETE FROM date_override_removed_periods WHERE override_id = $1")
            .bind(id.0)
            .execute(&mut *tx)
            .await?;

          if !removals.is_empty() {
            let mut query = QueryBuilder::<Postgres>::new(
              r#"
              INSERT INTO date_override_removed_periods (
                override_id, period_index
              )
              "#,
            );

            query.push_values(removals.iter(), |mut row, period_id| {
              row.push_bind(id.0).push_bind(i32::from(period_id.0));
            });

            query.build().execute(&mut *tx).await?;
          }

          has_changes = true;
        }
      }
    }

    if !has_changes {
      tx.rollback().await?;
      return Ok(UpdateResult::Unchanged(override_));
    }

    add_update(&mut separated, "updated_by", updated_by);
    add_update(&mut separated, "updated_at", Utc::now());

    query.push(" WHERE id = ").push_bind(override_.id.0);
    query.push(
      r#"
      RETURNING id, date, mode, reason, replace_weekday, recover_from_date,
                is_active, source, updated_by, created_at, updated_at
      "#,
    );
    let row = query
      .build_query_as::<DateOverrideRow>()
      .fetch_one(&mut *tx)
      .await?;

    let mut details = load_override_details(&mut tx, &[row.id]).await?;
    let row_details = details.remove(&row.id).unwrap_or_default();
    let updated = build_date_override(row, row_details)?;
    tx.commit().await?;
    Ok(UpdateResult::Updated(updated))
  }

  async fn delete(&self, id: OverrideId) -> DatabaseResult<Option<NaiveDate>> {
    let deleted =
      sqlx::query_scalar::<_, NaiveDate>("DELETE FROM date_overrides WHERE id = $1 RETURNING date")
        .bind(id.0)
        .fetch_optional(&self.0)
        .await?;

    Ok(deleted)
  }

  async fn bulk_delete(&self, ids: &[OverrideId]) -> DatabaseResult<Vec<(OverrideId, NaiveDate)>> {
    if ids.is_empty() {
      return Ok(Vec::new());
    }

    let ids: Vec<i64> = ids.iter().map(|id| id.0).collect();

    let rows = query_as::<_, (i64, NaiveDate)>(
      "WITH matched AS (
         SELECT id FROM date_overrides WHERE id = ANY($1) ORDER BY id FOR UPDATE
       )
       DELETE FROM date_overrides AS o USING matched WHERE o.id = matched.id RETURNING o.id, o.date",
    )
    .bind(&ids)
    .fetch_all(&self.0)
    .await?;

    let deleted = rows
      .into_iter()
      .map(|(id, date)| (OverrideId::new(id), date))
      .collect();

    Ok(deleted)
  }

  async fn bulk_update_active(
    &self,
    updates: &[ActiveUpdate],
    updated_by: Option<&str>,
  ) -> DatabaseResult<Vec<ActiveUpdateResult>> {
    if updates.is_empty() {
      return Ok(Vec::new());
    }

    let mut updates_by_id = HashMap::with_capacity(updates.len());
    for update in updates {
      updates_by_id.insert(update.id.0, update.is_active);
    }

    let (ids, statuses): (Vec<_>, Vec<_>) = updates_by_id.into_iter().unzip();

    // Lock matching rows in ID order so concurrent requests classify them using the status they update.
    let rows = query_as::<_, (i64, Option<NaiveDate>)>(
      r#"
      WITH matched AS MATERIALIZED (
        SELECT d.id, input.is_active, d.is_active IS DISTINCT FROM input.is_active AS needs_update
        FROM date_overrides AS d
        JOIN UNNEST($1::BIGINT[], $2::BOOLEAN[]) AS input(id, is_active) ON d.id = input.id
        ORDER BY d.id
        FOR NO KEY UPDATE OF d
      ), changed AS (
        UPDATE date_overrides AS d
        SET is_active = matched.is_active, updated_at = CURRENT_TIMESTAMP,
            updated_by = COALESCE($3, d.updated_by)
        FROM matched
        WHERE d.id = matched.id AND matched.needs_update
        RETURNING d.id, d.date
      )
      SELECT matched.id, changed.date
      FROM matched LEFT JOIN changed USING (id)
      "#,
    )
    .bind(&ids)
    .bind(&statuses)
    .bind(updated_by)
    .fetch_all(&self.0)
    .await?;

    let result = rows
      .into_iter()
      .map(|(id, changed_date)| ActiveUpdateResult {
        id: OverrideId::new(id),
        changed_date,
      })
      .collect();

    Ok(result)
  }
}
